//! Native Windows WASAPI playback backend for [`super::AudioSink`].

use std::ffi::c_void;
use std::ptr::{copy_nonoverlapping, null_mut};
use std::time::{Duration, Instant};

use super::{AudioBackend, AudioSpec, SinkBackend, SinkError};

#[repr(C)]
#[derive(Clone, Copy)]
struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

#[repr(C, packed(1))]
struct WaveFormatExtensible {
    format_tag: u16,
    channels: u16,
    samples_per_sec: u32,
    avg_bytes_per_sec: u32,
    block_align: u16,
    bits_per_sample: u16,
    cb_size: u16,
    valid_bits_per_sample: u16,
    channel_mask: u32,
    sub_format: Guid,
}

const CLSID_MM_DEVICE_ENUMERATOR: Guid = Guid {
    data1: 0xbcde0395,
    data2: 0xe52f,
    data3: 0x467c,
    data4: [0x8e, 0x3d, 0xc4, 0x57, 0x92, 0x91, 0x69, 0x2e],
};

const IID_IMM_DEVICE_ENUMERATOR: Guid = Guid {
    data1: 0xa95664d2,
    data2: 0x9614,
    data3: 0x4f35,
    data4: [0xa7, 0x46, 0xde, 0x8d, 0xb6, 0x36, 0x17, 0xe6],
};

const IID_I_AUDIO_CLIENT: Guid = Guid {
    data1: 0x1cb9ad4c,
    data2: 0xdbfa,
    data3: 0x4c32,
    data4: [0xb1, 0x78, 0xc2, 0xf5, 0x68, 0xa7, 0x03, 0xb2],
};

const IID_I_AUDIO_RENDER_CLIENT: Guid = Guid {
    data1: 0xf294acfc,
    data2: 0x3146,
    data3: 0x4483,
    data4: [0xa7, 0xbf, 0xad, 0xdc, 0xa7, 0xc2, 0x60, 0xe2],
};

const KSDATAFORMAT_SUBTYPE_IEEE_FLOAT: Guid = Guid {
    data1: 0x00000003,
    data2: 0x0000,
    data3: 0x0010,
    data4: [0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71],
};

const COINIT_MULTITHREADED: u32 = 0x0;
const CLSCTX_ALL: u32 = 23;
const E_RENDER: u32 = 0;
const E_CONSOLE: u32 = 0;
const AUDCLNT_SHAREMODE_SHARED: u32 = 0;
const AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM: u32 = 0x8000_0000;
const AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY: u32 = 0x0800_0000;
const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;

unsafe extern "system" {
    fn LoadLibraryA(name: *const u8) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
}

type CoInitializeExFn = unsafe extern "system" fn(*mut c_void, u32) -> i32;
type CoCreateInstanceFn =
    unsafe extern "system" fn(*const Guid, *mut c_void, u32, *const Guid, *mut *mut c_void) -> i32;

type ReleaseFn = unsafe extern "system" fn(*mut c_void) -> u32;
type GetDefaultAudioEndpointFn =
    unsafe extern "system" fn(*mut c_void, u32, u32, *mut *mut c_void) -> i32;
type ActivateFn =
    unsafe extern "system" fn(*mut c_void, *const Guid, u32, *mut c_void, *mut *mut c_void) -> i32;
type InitializeFn = unsafe extern "system" fn(
    *mut c_void,
    u32,
    u32,
    i64,
    i64,
    *const WaveFormatExtensible,
    *const c_void,
) -> i32;
type GetBufferSizeFn = unsafe extern "system" fn(*mut c_void, *mut u32) -> i32;
type GetCurrentPaddingFn = unsafe extern "system" fn(*mut c_void, *mut u32) -> i32;
type SimpleMethodFn = unsafe extern "system" fn(*mut c_void) -> i32;
type GetServiceFn = unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32;
type GetBufferFn = unsafe extern "system" fn(*mut c_void, u32, *mut *mut u8) -> i32;
type ReleaseBufferFn = unsafe extern "system" fn(*mut c_void, u32, u32) -> i32;

unsafe fn vtable_entry(obj: *mut c_void, index: usize) -> *const c_void {
    // SAFETY: COM object starts with a pointer to its vtable.
    unsafe {
        let vt = *(obj as *const *const *const c_void);
        *vt.add(index)
    }
}

unsafe fn com_release(obj: *mut c_void) {
    if !obj.is_null() {
        // SAFETY: `IUnknown::Release` is at slot 2.
        let release: ReleaseFn = unsafe { std::mem::transmute(vtable_entry(obj, 2)) };
        unsafe { release(obj) };
    }
}

fn ensure_com_init() -> Result<(), SinkError> {
    let ole32 = unsafe { LoadLibraryA(c"ole32.dll".as_ptr().cast()) };
    if ole32.is_null() {
        return Err(SinkError::BackendUnavailable("ole32.dll"));
    }
    let co_init_sym = unsafe { GetProcAddress(ole32, c"CoInitializeEx".as_ptr().cast()) };
    if co_init_sym.is_null() {
        return Err(SinkError::BackendUnavailable("CoInitializeEx"));
    }
    let co_init: CoInitializeExFn = unsafe { std::mem::transmute(co_init_sym) };
    let hr = unsafe { co_init(null_mut(), COINIT_MULTITHREADED) };
    const RPC_E_CHANGED_MODE: i32 = -2147417850; // 0x80010106
    if hr < 0 && hr != RPC_E_CHANGED_MODE {
        return Err(SinkError::OpenFailed(format!("CoInitializeEx failed: {hr:#x}")));
    }
    Ok(())
}

pub(super) struct WasapiBackend {
    client: *mut c_void,
    render: *mut c_void,
    channels: usize,
    buffer_frames: u32,
}

// SAFETY: `IAudioClient` and `IAudioRenderClient` are MTA COM pointers used exclusively
// by the single audio sink worker thread once `open` hands ownership to it.
unsafe impl Send for WasapiBackend {}

impl WasapiBackend {
    pub(super) fn open(spec: AudioSpec) -> Result<Self, SinkError> {
        ensure_com_init()?;
        let ole32 = unsafe { LoadLibraryA(c"ole32.dll".as_ptr().cast()) };
        let co_create_sym = unsafe { GetProcAddress(ole32, c"CoCreateInstance".as_ptr().cast()) };
        if co_create_sym.is_null() {
            return Err(SinkError::BackendUnavailable("CoCreateInstance"));
        }
        let co_create: CoCreateInstanceFn = unsafe { std::mem::transmute(co_create_sym) };

        let mut enumerator: *mut c_void = null_mut();
        let hr = unsafe {
            co_create(
                &CLSID_MM_DEVICE_ENUMERATOR,
                null_mut(),
                CLSCTX_ALL,
                &IID_IMM_DEVICE_ENUMERATOR,
                &mut enumerator,
            )
        };
        if hr < 0 || enumerator.is_null() {
            return Err(SinkError::OpenFailed(format!(
                "MMDeviceEnumerator failed: {hr:#x}"
            )));
        }

        let mut device: *mut c_void = null_mut();
        let get_default: GetDefaultAudioEndpointFn =
            unsafe { std::mem::transmute(vtable_entry(enumerator, 4)) };
        let hr = unsafe { get_default(enumerator, E_RENDER, E_CONSOLE, &mut device) };
        unsafe { com_release(enumerator) };
        if hr < 0 || device.is_null() {
            return Err(SinkError::OpenFailed(format!(
                "GetDefaultAudioEndpoint failed: {hr:#x}"
            )));
        }

        let mut client: *mut c_void = null_mut();
        let activate: ActivateFn = unsafe { std::mem::transmute(vtable_entry(device, 3)) };
        let hr = unsafe { activate(device, &IID_I_AUDIO_CLIENT, CLSCTX_ALL, null_mut(), &mut client) };
        unsafe { com_release(device) };
        if hr < 0 || client.is_null() {
            return Err(SinkError::OpenFailed(format!(
                "IMMDevice::Activate(IAudioClient) failed: {hr:#x}"
            )));
        }

        let block_align = spec.channels * 4;
        let fmt = WaveFormatExtensible {
            format_tag: WAVE_FORMAT_EXTENSIBLE,
            channels: spec.channels,
            samples_per_sec: spec.sample_rate,
            avg_bytes_per_sec: spec.sample_rate * u32::from(block_align),
            block_align,
            bits_per_sample: 32,
            cb_size: 22,
            valid_bits_per_sample: 32,
            channel_mask: spec.channel_mask,
            sub_format: KSDATAFORMAT_SUBTYPE_IEEE_FLOAT,
        };
        // 100-nanosecond units; clamp at least 40ms for shared-mode stability.
        let duration_hns = ((u64::from(spec.buffer_frames) * 10_000_000) / u64::from(spec.sample_rate))
            .max(400_000) as i64;
        let initialize: InitializeFn = unsafe { std::mem::transmute(vtable_entry(client, 3)) };
        let hr = unsafe {
            initialize(
                client,
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                duration_hns,
                0,
                &fmt,
                null_mut(),
            )
        };
        if hr < 0 {
            unsafe { com_release(client) };
            return Err(SinkError::OpenFailed(format!(
                "IAudioClient::Initialize failed: {hr:#x}"
            )));
        }

        let mut buffer_frames = 0u32;
        let get_buf_size: GetBufferSizeFn =
            unsafe { std::mem::transmute(vtable_entry(client, 4)) };
        let hr = unsafe { get_buf_size(client, &mut buffer_frames) };
        if hr < 0 || buffer_frames == 0 {
            unsafe { com_release(client) };
            return Err(SinkError::OpenFailed(format!(
                "IAudioClient::GetBufferSize failed: {hr:#x}"
            )));
        }

        let mut render: *mut c_void = null_mut();
        let get_service: GetServiceFn = unsafe { std::mem::transmute(vtable_entry(client, 14)) };
        let hr = unsafe { get_service(client, &IID_I_AUDIO_RENDER_CLIENT, &mut render) };
        if hr < 0 || render.is_null() {
            unsafe { com_release(client) };
            return Err(SinkError::OpenFailed(format!(
                "IAudioClient::GetService(IAudioRenderClient) failed: {hr:#x}"
            )));
        }

        let start: SimpleMethodFn = unsafe { std::mem::transmute(vtable_entry(client, 10)) };
        let hr = unsafe { start(client) };
        if hr < 0 {
            unsafe {
                com_release(render);
                com_release(client);
            }
            return Err(SinkError::OpenFailed(format!(
                "IAudioClient::Start failed: {hr:#x}"
            )));
        }

        Ok(Self {
            client,
            render,
            channels: spec.channels as usize,
            buffer_frames,
        })
    }
}

impl AudioBackend for WasapiBackend {
    fn kind(&self) -> SinkBackend {
        SinkBackend::Wasapi
    }

    fn write_period(&mut self, samples: &[f32], frames: usize) -> Result<(), String> {
        let mut written = 0usize;
        let deadline = Instant::now() + Duration::from_millis(500);
        let get_padding: GetCurrentPaddingFn =
            unsafe { std::mem::transmute(vtable_entry(self.client, 6)) };
        let get_buffer: GetBufferFn =
            unsafe { std::mem::transmute(vtable_entry(self.render, 3)) };
        let release_buffer: ReleaseBufferFn =
            unsafe { std::mem::transmute(vtable_entry(self.render, 4)) };

        while written < frames {
            let mut padding = 0u32;
            let hr = unsafe { get_padding(self.client, &mut padding) };
            if hr < 0 {
                return Err(format!("IAudioClient::GetCurrentPadding failed: {hr:#x}"));
            }
            let avail = self.buffer_frames.saturating_sub(padding) as usize;
            if avail == 0 {
                if Instant::now() >= deadline {
                    return Err("WASAPI render buffer timed out".into());
                }
                std::thread::sleep(Duration::from_millis(2));
                continue;
            }
            let chunk = avail.min(frames - written);
            let mut ptr: *mut u8 = null_mut();
            let hr = unsafe { get_buffer(self.render, chunk as u32, &mut ptr) };
            if hr < 0 || ptr.is_null() {
                return Err(format!("IAudioRenderClient::GetBuffer failed: {hr:#x}"));
            }
            let count = chunk * self.channels;
            let src = &samples[written * self.channels..written * self.channels + count];
            // SAFETY: WASAPI allocated `chunk` frames of `channels * 4` bytes at `ptr`.
            unsafe {
                copy_nonoverlapping(src.as_ptr(), ptr.cast::<f32>(), count);
            }
            let hr = unsafe { release_buffer(self.render, chunk as u32, 0) };
            if hr < 0 {
                return Err(format!("IAudioRenderClient::ReleaseBuffer failed: {hr:#x}"));
            }
            written += chunk;
        }
        Ok(())
    }

    fn flush(&mut self) {
        unsafe {
            let stop: SimpleMethodFn = std::mem::transmute(vtable_entry(self.client, 11));
            let reset: SimpleMethodFn = std::mem::transmute(vtable_entry(self.client, 12));
            let start: SimpleMethodFn = std::mem::transmute(vtable_entry(self.client, 10));
            let _ = stop(self.client);
            let _ = reset(self.client);
            let _ = start(self.client);
        }
    }
}

impl Drop for WasapiBackend {
    fn drop(&mut self) {
        unsafe {
            let stop: SimpleMethodFn = std::mem::transmute(vtable_entry(self.client, 11));
            let _ = stop(self.client);
            com_release(self.render);
            com_release(self.client);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{AudioSink, SampleFormat};

    #[test]
    fn wasapi_opens_or_falls_back_cleanly_on_windows() {
        let spec = AudioSpec {
            sample_rate: 48_000,
            channels: 2,
            channel_mask: super::super::super::speakers::STEREO,
            format: SampleFormat::F32,
            period_frames: 480,
            buffer_frames: 1920,
            reserve_frames: 0,
        };
        match WasapiBackend::open(spec) {
            Ok(mut backend) => {
                assert_eq!(backend.kind(), SinkBackend::Wasapi);
                let silence = vec![0.0f32; 480 * 2];
                backend.write_period(&silence, 480).unwrap();
                backend.flush();
            }
            Err(SinkError::OpenFailed(msg)) => {
                // Headless machines without an active audio endpoint should still fall back cleanly via AudioSink.
                let sink = AudioSink::open(spec).unwrap();
                sink.stop();
                assert!(!msg.is_empty());
            }
            Err(other) => panic!("unexpected WASAPI error: {other:?}"),
        }
    }
}
