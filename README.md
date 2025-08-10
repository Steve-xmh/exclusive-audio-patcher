# Exclusive Audio Patcher

This is an audio patcher library aiming for Windows game that using WASAPI
to force enable exclusive mode. Especially for rhythm games with only share
mode or for low latency scenario. This also provided a way to capture audio
buffer by hooking `IAudioRenderClient::GetBuffer` and
`IAudioRenderClient::ReleaseBuffer` and pipe it to whatever you want.

This patcher is created mainly for my
[Exclusive Audio Mod for Taiko no Tatsujin - Rhythm Festival](https://github.com/Steve-xmh/TnTRFMod.ExclusiveAudio)
to improve performance and keep away from GC latency.

## Usage

You have to write your own loader code in order to use this patcher.

This patcher exposed these API functions:

### `extern "stdcall" fn initialize()`

Initialize the patcher.

### `extern "stdcall" fn set_init_params(sample_rate: u32, bits_per_sample: u16)`

Set the initialization parameters for the patcher, this should be called **before** the `initialize` function.

### `extern "stdcall" fn get_target_format() -> *mut WAVEFORMATEXTENSIBLE`

Get the target audio format for the patcher, this should be called **after** the `initialize` function.

### `extern "stdcall" fn set_on_audio_callback(cb: extern "stdcall" fn(*const AudioDataArgs))`

Set the audio callback function for the patcher, this will be called when `IAudioRenderClient::ReleaseBuffer` is invoked.

This function can be called anytime, but prefers invoke before `initialize` function.

The audio data may have latency because it is processed in a separate thread without blocking the main audio thread.

The `AudioDataArgs` structure definition:

```rust
#[repr(C)]
pub struct AudioDataArgs {
    pub data_ptr: usize,
    pub data_len: usize,
    pub timestamp: i64,
    pub format: WAVEFORMATEXTENSIBLE,
}
```

## License

This project is licensed under the WTFPL.
