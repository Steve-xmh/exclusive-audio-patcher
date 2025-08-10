use windows::{
    Win32::Media::Audio::{WAVEFORMATEX, WAVEFORMATEXTENSIBLE},
    core::GUID,
};

pub const WAVE_FORMAT_EXTENSIBLE_TAG: u16 = 0xFFFE;
pub const WAVE_FORMAT_PCM_TAG: u16 = 0x0001;

pub const KSDATAFORMAT_SUBTYPE_PCM: GUID = GUID::from_u128(0x00000001_0000_0010_8000_00aa00389b71);

pub fn process_wave_format(format: *const WAVEFORMATEX) -> WAVEFORMATEXTENSIBLE {
    let is_ex = unsafe {
        format.as_ref().expect("can't get WAVEFORMATEX").wFormatTag == WAVE_FORMAT_EXTENSIBLE_TAG
    };

    let init_params = crate::INIT_PARAMS.get().cloned().unwrap_or_default();
    let mix_format = crate::MIX_FORMAT
        .get()
        .expect("Mix format not set, is initialize function correctly called?");

    let bits_per_sample = if init_params.bits_per_sample != 0 {
        init_params.bits_per_sample
    } else {
        mix_format.wBitsPerSample
    };
    let sample_rate = if init_params.sample_rate != 0 {
        init_params.sample_rate
    } else {
        mix_format.nSamplesPerSec
    };

    if is_ex {
        let mut format = unsafe { *(format as *const WAVEFORMATEXTENSIBLE) };

        if bits_per_sample != 0 {
            format.Format.wBitsPerSample = bits_per_sample;
        }

        if sample_rate != 0 {
            format.Format.nSamplesPerSec = sample_rate;
        }

        format.Format.nChannels = 2;
        format.Format.nBlockAlign = (format.Format.wBitsPerSample * format.Format.nChannels) / 8;
        format.Samples.wValidBitsPerSample = bits_per_sample.min(24);
        format.Format.nAvgBytesPerSec =
            format.Format.nSamplesPerSec * format.Format.nBlockAlign as u32;
        format.dwChannelMask = 0b11;
        format.Format.cbSize = 22;
        format.SubFormat = KSDATAFORMAT_SUBTYPE_PCM;

        format
    } else {
        let mut format = unsafe { *format };

        format.wFormatTag = WAVE_FORMAT_PCM_TAG;
        format.cbSize = 0;

        if bits_per_sample != 0 {
            format.wBitsPerSample = bits_per_sample;
        }

        if sample_rate != 0 {
            format.nSamplesPerSec = sample_rate;
        }

        format.nChannels = 2;
        format.nBlockAlign = (format.wBitsPerSample * format.nChannels) / 8;
        format.nAvgBytesPerSec = format.nSamplesPerSec * format.nBlockAlign as u32;

        WAVEFORMATEXTENSIBLE {
            Format: format,
            ..Default::default()
        }
    }
}
