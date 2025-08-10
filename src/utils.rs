use windows::Win32::{
    Media::Audio::{WAVEFORMATEX, WAVEFORMATEXTENSIBLE},
    System::Memory::{PAGE_EXECUTE_READWRITE, PAGE_PROTECTION_FLAGS, VirtualProtect},
};

use crate::{eap_println, wave_format::WAVE_FORMAT_EXTENSIBLE_TAG};

pub fn print_wave_format_info(title: &str, pwf: *const WAVEFORMATEX) {
    let wf = unsafe { pwf.as_ref() }.expect("WAVEFORMATEX pointer is null");
    let w_format_tag = wf.wFormatTag;
    let n_channels = wf.nChannels;
    let n_sample_per_sec = wf.nSamplesPerSec;
    let n_avg_bytes_per_sec = wf.nAvgBytesPerSec;
    let n_block_align = wf.nBlockAlign;
    let w_bits_per_sample = wf.wBitsPerSample;
    let cb_size = wf.cbSize;
    eap_println!("{}:", title);
    eap_println!("\t- FormatTag: {w_format_tag}");
    eap_println!("\t- Channels: {n_channels}");
    eap_println!("\t- Sample Rate: {n_sample_per_sec}");
    eap_println!("\t- Avg Bytes/Sec: {n_avg_bytes_per_sec}");
    eap_println!("\t- BlockAlign: {n_block_align}");
    eap_println!("\t- Bits/Sample: {w_bits_per_sample}");
    eap_println!("\t- CbSize: {cb_size}");
    if w_format_tag == WAVE_FORMAT_EXTENSIBLE_TAG {
        unsafe {
            let ext = &*(pwf as *const _ as *const WAVEFORMATEXTENSIBLE);
            let samples = ext.Samples.wValidBitsPerSample;
            let dw_channel_mask = ext.dwChannelMask;
            let sub_format = ext.SubFormat;
            eap_println!("\t- Samples (ValidBitsPerSample): {samples}",);
            eap_println!("\t- ChannelMask: 0b{dw_channel_mask:b}");
            eap_println!("\t- SubFormat: {sub_format:?}");
        }
    }
}

// 写内存 (用于替换日志回调等)
pub unsafe fn write_memory<T: Copy>(location: *mut T, value: T) {
    unsafe {
        let size = size_of::<T>();
        let mut old = PAGE_PROTECTION_FLAGS(0);
        // 使内存可写
        let _ = VirtualProtect(
            location as *const _,
            size,
            PAGE_PROTECTION_FLAGS(PAGE_EXECUTE_READWRITE.0),
            &mut old,
        );
        std::ptr::write(location, value);
        let mut _tmp = PAGE_PROTECTION_FLAGS(0);
        // 恢复原保护
        let _ = VirtualProtect(location as *const _, size, old, &mut _tmp);
    }
}
