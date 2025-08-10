use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration; // 扩展
use std::{ffi::c_void, sync::OnceLock};
use std::{ops::Deref, sync::mpsc::Sender};

use anyhow::{Context, Result};
use windows::Win32::Media::Audio::{self, *};
use windows::Win32::System::Com::*;

mod hooks;
mod utils;
mod wave_format;

macro_rules! eap_println {
    () => { ::std::println!("[ExclusiveAudioPatcher]"); };
    ($($arg:tt)*) => { ::std::println!("[ExclusiveAudioPatcher] {}", ::std::format_args!($($arg)*)); };
}

// 允许在整个 crate 内使用
pub(crate) use eap_println;

use crate::wave_format::process_wave_format;

static INITIALIZED: AtomicBool = AtomicBool::new(false);
static MIX_FORMAT: OnceLock<WAVEFORMATEX> = OnceLock::new();
static CONFIG_FORMAT: OnceLock<WAVEFORMATEXTENSIBLE> = OnceLock::new();
static BUFFER_DURATION: OnceLock<Duration> = OnceLock::new();

static SHOWED_UNSUPPORTED: AtomicBool = AtomicBool::new(false);
static CALIBRATED_BUFFER: OnceLock<Duration> = OnceLock::new();

#[repr(C)]
pub struct AudioDataArgs {
    pub data_ptr: usize,
    pub data_len: usize,
    pub timestamp: i64,
    pub format: WAVEFORMATEXTENSIBLE,
}

#[repr(C)]
pub struct AudioDataEvent {
    pub data: Vec<u8>,
    pub timestamp: i64,
    pub format: WAVEFORMATEXTENSIBLE,
}

type AudioDataCallback = extern "stdcall" fn(*const AudioDataArgs);

static AUDIO_CALLBACK: OnceLock<AudioDataCallback> = OnceLock::new();

pub static AUDIO_SX: OnceLock<Sender<AudioDataEvent>> = OnceLock::new();

#[unsafe(no_mangle)]
pub extern "stdcall" fn set_on_audio_callback(cb: AudioDataCallback) {
    let _ = AUDIO_CALLBACK.set(cb);
}

#[unsafe(no_mangle)]
pub extern "stdcall" fn initialize() {
    if INITIALIZED.swap(true, Ordering::SeqCst) {
        return;
    }
    eap_println!("Starting exclusive audio patch (Rust)");

    if let Err(e) = check_wave_format() {
        eap_println!("Error during wave format check: {e:?}");
        return;
    }

    let (audio_sx, audio_rx) = std::sync::mpsc::channel();

    AUDIO_SX.set(audio_sx).expect("Failed to set audio sender");

    std::thread::Builder::new()
        .name("ExclusiveAudioPatcher Audio Thread".to_string())
        .spawn(move || {
            eap_println!("Audio sender thread started");
            while let Ok(args) = audio_rx.recv() {
                if let Some(callback) = AUDIO_CALLBACK.get() {
                    // eap_println!(
                    //     "Received audio data: {} bytes, timestamp: {}",
                    //     args.data.len(),
                    //     args.timestamp
                    // );
                    let args = AudioDataArgs {
                        data_ptr: args.data.as_ptr() as usize,
                        data_len: args.data.len(),
                        timestamp: args.timestamp,
                        format: args.format,
                    };
                    (callback)(&args);
                }
            }
            eap_println!("Audio sender thread ended");
        })
        .expect("Failed to spawn audio thread");

    eap_println!("Exclusive audio client feature is ready, waiting for initialization");
}

fn check_wave_format() -> Result<()> {
    unsafe {
        // 0x80010106
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }

    // 创建设备枚举器
    let enumerator: IMMDeviceEnumerator = unsafe {
        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
            .context("Failed to create MMDeviceEnumerator instance")?
    };
    let device = unsafe {
        enumerator
            .GetDefaultAudioEndpoint(eRender, eConsole)
            .context("Failed to get default audio render endpoint (eRender/eConsole)")?
    };
    let audio_client: IAudioClient3 = unsafe {
        device
            .Activate(CLSCTX_ALL, None)
            .context("Failed to activate IAudioClient3 from default endpoint")?
    };

    // 获取混合格式
    let mix_ptr = unsafe {
        let ptr = audio_client
            .GetMixFormat()
            .context("Failed to retrieve mix format via IAudioClient3::GetMixFormat")?; // 返回 *mut WAVEFORMATEX
        let wf = *ptr;
        CoTaskMemFree(Some(ptr as *const c_void));
        wf
    };
    MIX_FORMAT.set(mix_ptr).ok();
    utils::print_wave_format_info("Shared mode mix format", &mix_ptr);

    // 设备周期 => buffer duration (单位: 100ns)
    let mut def_period: i64 = 0;
    let mut min_period: i64 = 0;
    unsafe {
        audio_client
            .GetDevicePeriod(Some(&mut def_period), Some(&mut min_period))
            .context("Failed to get device period (GetDevicePeriod)")?;
    }
    let buffer_duration = Duration::from_nanos(min_period as u64 * 100);
    BUFFER_DURATION.set(buffer_duration).ok();
    eap_println!("Exclusive mode buffer duration: {:?}", buffer_duration);

    let vtable = windows::core::Interface::vtable(audio_client.deref().deref());

    hooks::ORIG_IAUDIO_CLIENT_INITIALIZE
        .set(vtable.Initialize)
        .unwrap();
    unsafe {
        utils::write_memory(
            &vtable.Initialize as *const _ as *mut _,
            hooks::hook_iaudio_client_initialize as usize,
        );
    }

    Ok(())
}
// 初始化参数
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct InitParams {
    pub sample_rate: u32,     // 0 => 使用混合格式
    pub bits_per_sample: u16, // 0 => 使用混合格式
}
pub static INIT_PARAMS: OnceLock<InitParams> = OnceLock::new();

#[unsafe(no_mangle)]
pub extern "stdcall" fn set_init_params(sample_rate: u32, bits_per_sample: u16) {
    let _ = INIT_PARAMS.set(InitParams {
        sample_rate,
        bits_per_sample,
    });
}

#[unsafe(no_mangle)]
pub extern "stdcall" fn get_target_format() -> *mut WAVEFORMATEXTENSIBLE {
    let mix_format = MIX_FORMAT
        .get()
        .expect("Mix format not set, is initialize function correctly called?");
    let target_format = process_wave_format(&mix_format as *const _ as *const WAVEFORMATEX);
    let leaked_target_format = Box::leak(Box::new(target_format));
    leaked_target_format
}
