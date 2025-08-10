use std::sync::atomic::Ordering;
use std::time::Duration; // 扩展
use std::{ffi::c_void, sync::OnceLock};
use std::{
    sync::atomic::AtomicPtr,
    time::{SystemTime, UNIX_EPOCH},
}; // 新增

use windows::core::GUID;
use windows::core::Interface;
use windows::{Win32::Media::Audio::*, core::HRESULT};

use crate::{
    utils::{print_wave_format_info, write_memory},
    *,
};

pub static ORIG_IAUDIO_CLIENT_INITIALIZE: OnceLock<
    unsafe extern "system" fn(
        *mut core::ffi::c_void,
        AUDCLNT_SHAREMODE,
        u32,
        i64,
        i64,
        *const WAVEFORMATEX,
        *const GUID,
    ) -> HRESULT,
> = OnceLock::new();

pub unsafe extern "system" fn hook_iaudio_client_initialize(
    this: *mut core::ffi::c_void,
    _share_mode: AUDCLNT_SHAREMODE,
    stream_flags: u32,
    _frame_duration: i64,
    _buffer_duration: i64,
    format: *const WAVEFORMATEX,
    session_id: *const GUID,
) -> HRESULT {
    if SHOWED_UNSUPPORTED.load(Ordering::SeqCst) {
        let orig = ORIG_IAUDIO_CLIENT_INITIALIZE.get().unwrap();
        return unsafe {
            orig(
                this,
                AUDCLNT_SHAREMODE_SHARED,
                stream_flags,
                0,
                0,
                format,
                session_id,
            )
        };
    }

    let orig_iaudio_client_initialize = ORIG_IAUDIO_CLIENT_INITIALIZE
        .get()
        .expect("Original Initialize function not set");

    let base_format = unsafe { *format }; // 原始格式副本 (可被配置覆盖)

    print_wave_format_info("Orig format", &base_format);

    let processed_format = crate::wave_format::process_wave_format(format);
    let _ = CONFIG_FORMAT.set(processed_format);

    print_wave_format_info("processed_format", &processed_format.Format);

    let chosen_duration = CALIBRATED_BUFFER
        .get()
        .copied()
        .or_else(|| BUFFER_DURATION.get().copied())
        .unwrap_or_default();
    let duration_100ns = (chosen_duration.as_nanos() / 100) as i64; // 100ns 单位

    eap_println!("Initializing exclusive audio client... (chosen buffer {chosen_duration:?})");

    let result = unsafe {
        orig_iaudio_client_initialize(
            this,
            AUDCLNT_SHAREMODE_EXCLUSIVE,
            stream_flags,
            duration_100ns,
            duration_100ns,
            &processed_format as *const _ as *const _,
            session_id,
        )
    };

    let code = result.0 as u32;
    eap_println!("Initialize returned: 0x{code:08X}");

    match code {
        0 => {
            // 设置 IAudioRenderClient Hook
            unsafe {
                setup_render_client_hooks(this);
            }
            eap_println!("Exclusive audio client initialized successfully!");
            result
        }
        0x8889000a => {
            eap_println!("WARN: The audio device is already in use, waiting for release...");
            result
        }
        0x88890019 if CALIBRATED_BUFFER.get().is_none() => {
            eap_println!("WARN: Buffer size not aligned, recalculating buffer duration...");
            unsafe {
                let audio_client = IAudioClient3::from_raw_borrowed(&this)
                    .expect("can't get IAudioClient3 reference");
                if let Ok(frame_count) = audio_client.GetBufferSize() {
                    let sample_rate = CONFIG_FORMAT
                        .get()
                        .map(|e| e.Format.nSamplesPerSec)
                        .unwrap_or(base_format.nSamplesPerSec.max(1));
                    let new_ticks = (frame_count as u64 * 10_000_000u64) / sample_rate as u64; // 100ns tick
                    let new_duration = Duration::from_nanos(new_ticks * 100);
                    let _ = CALIBRATED_BUFFER.set(new_duration);
                    eap_println!("WARN: New calibrated buffer duration: {:?}", new_duration);
                } else {
                    eap_println!("WARN: Failed to get buffer size for calibration");
                }
            }
            result
        }
        _ => {
            if !SHOWED_UNSUPPORTED.swap(true, Ordering::SeqCst) {
                eap_println!(
                    "Unsupported wave format for exclusive initialization (HRESULT=0x{code:08X}), falling back to shared mode"
                );
                print_wave_format_info("Tried exclusive format", &processed_format.Format);
            }
            unsafe {
                orig_iaudio_client_initialize(
                    this,
                    AUDCLNT_SHAREMODE_SHARED,
                    stream_flags,
                    0,
                    0,
                    &processed_format.Format,
                    session_id,
                )
            }
        }
    }
}

static ORIG_IAUDIO_RENDER_CLIENT_GET_BUFFER: OnceLock<
    unsafe extern "system" fn(*mut c_void, u32, *mut *mut u8) -> HRESULT,
> = OnceLock::new();
static ORIG_IAUDIO_RENDER_CLIENT_RELEASE_BUFFER: OnceLock<
    unsafe extern "system" fn(*mut c_void, u32, u32) -> HRESULT,
> = OnceLock::new();
static LAST_RENDER_PTR: AtomicPtr<u8> = AtomicPtr::new(std::ptr::null_mut());

pub unsafe fn setup_render_client_hooks(audio_client_ptr: *mut c_void) {
    use std::mem::ManuallyDrop;
    let audio_client =
        unsafe { ManuallyDrop::new(IAudioClient3::from_raw(audio_client_ptr as *mut _)) };
    let render_client_res = unsafe { audio_client.GetService::<IAudioRenderClient>() };
    if let Ok(render_client) = render_client_res {
        let vtbl = windows::core::Interface::vtable(&render_client);
        if ORIG_IAUDIO_RENDER_CLIENT_GET_BUFFER.get().is_none() {
            let _ = ORIG_IAUDIO_RENDER_CLIENT_GET_BUFFER.set(vtbl.GetBuffer);
            unsafe {
                write_memory(
                    &vtbl.GetBuffer as *const _ as *mut _,
                    hook_audio_render_client_get_buffer as usize,
                );
            }
        }
        if ORIG_IAUDIO_RENDER_CLIENT_RELEASE_BUFFER.get().is_none() {
            let _ = ORIG_IAUDIO_RENDER_CLIENT_RELEASE_BUFFER.set(vtbl.ReleaseBuffer);
            unsafe {
                write_memory(
                    &vtbl.ReleaseBuffer as *const _ as *mut _,
                    hook_audio_render_client_release_buffer as usize,
                );
            }
        }
        eap_println!("IAudioRenderClient hooks installed");
    } else {
        eap_println!("WARN: Failed to get IAudioRenderClient for hooking");
    }
}

pub unsafe extern "system" fn hook_audio_render_client_get_buffer(
    this: *mut c_void,
    num_frames: u32,
    pp_data: *mut *mut u8,
) -> HRESULT {
    let orig = ORIG_IAUDIO_RENDER_CLIENT_GET_BUFFER.get().unwrap();
    let hr = unsafe { orig(this, num_frames, pp_data) };
    if hr.is_ok() && !pp_data.is_null() {
        // unsafe 读指针
        let ptr = unsafe { *pp_data };
        if !ptr.is_null() {
            LAST_RENDER_PTR.store(ptr, Ordering::SeqCst);
        }
    }
    hr
}

pub unsafe extern "system" fn hook_audio_render_client_release_buffer(
    this: *mut c_void,
    num_frames_written: u32,
    flags: u32,
) -> HRESULT {
    let ptr = LAST_RENDER_PTR.load(Ordering::SeqCst);
    if !ptr.is_null() {
        if let Some(cfg) = CONFIG_FORMAT.get() {
            let bytes_per_frame =
                (cfg.Format.wBitsPerSample as usize / 8) * cfg.Format.nChannels as usize;
            let total = num_frames_written as usize * bytes_per_frame;
            if total > 0 {
                // 复制数据 (unsafe slice 创建)
                let data_slice = unsafe { std::slice::from_raw_parts(ptr, total) };
                let data_slice = data_slice.to_vec();
                let ts = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default();
                let args = AudioDataEvent {
                    data: data_slice,
                    timestamp: (ts.as_nanos() / 100) as i64,
                    format: *cfg,
                };
                if let Some(audio_sx) = crate::AUDIO_SX.get() {
                    let _ = audio_sx.send(args);
                }
            }
        }
    }
    let orig = ORIG_IAUDIO_RENDER_CLIENT_RELEASE_BUFFER.get().unwrap();
    let hr = unsafe { orig(this, num_frames_written, flags) };
    LAST_RENDER_PTR.store(std::ptr::null_mut(), Ordering::SeqCst);
    hr
}
