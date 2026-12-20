//! MP4 (H.264) backgrounds played with Windows Media Foundation, which ships with Windows 10/11,
//! so no codec DLL is bundled. Decoding and the YUV to RGB32 conversion run on the GPU (DXVA through
//! a D3D11 device) when there is one, else in software. Frames are turned into upright RGBA here and
//! handed to the UI at the video's own pace; at the end the reader seeks back to 0 and goes on.

use egui::{Color32, ColorImage};
use std::path::Path;
use std::sync::mpsc::SyncSender;

/// Decodes `path` in a loop until the receiver is dropped. Each frame goes with its duration in seconds.
#[cfg(windows)]
pub fn play(path: &Path, tx: SyncSender<(ColorImage, f32)>) -> Result<(), String> {
    use windows::core::{Interface, GUID, HSTRING, PROPVARIANT};
    use windows::Win32::Foundation::BOOL;
    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
    fn e(what: &'static str) -> impl Fn(windows::core::Error) -> String {
        move |err| format!("{what}: {err}")
    }
    unsafe {
        let com = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        MFStartup(MF_VERSION, MFSTARTUP_FULL).map_err(e("Media Foundation"))?;
        let run = || -> Result<(), String> {
            let mut attrs = None;
            MFCreateAttributes(&mut attrs, 3).map_err(e("attributes"))?;
            let attrs = attrs.ok_or("attributes")?;
            // the software H.264 decoder and colour converter cost ~1.4 cores for a 1080p60 video
            match dxgi_manager() {
                Ok(m) => {
                    attrs.SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, &m).map_err(e("GPU decoding"))?;
                    attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1).map_err(e("GPU decoding"))?;
                    attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1).map_err(e("video processing"))?;
                    // no frame reordering queue in the decoder: fewer GPU frames held in RAM
                    attrs.SetUINT32(&MF_LOW_LATENCY, 1).map_err(e("low latency"))?;
                }
                Err(_) => attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1).map_err(e("video processing"))?,
            }
            // a built-in video is decoded straight from the exe's bytes, so no media\ file is written
            let reader = match crate::theme::builtin::video(&path.to_string_lossy()) {
                Some(bytes) => {
                    let stream = windows::Win32::System::Com::StructuredStorage::CreateStreamOnHGlobal(None, true).map_err(e("memory stream"))?;
                    stream.Write(bytes.as_ptr() as *const _, bytes.len() as u32, None).ok().map_err(e("memory stream"))?;
                    stream.Seek(0, windows::Win32::System::Com::STREAM_SEEK_SET, None).map_err(e("memory stream"))?;
                    let bs = MFCreateMFByteStreamOnStream(&stream).map_err(e("memory stream"))?;
                    MFCreateSourceReaderFromByteStream(&bs, &attrs).map_err(e("open video"))?
                }
                None => MFCreateSourceReaderFromURL(&HSTRING::from(path), &attrs).map_err(e("open video"))?,
            };
            let vs = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
            reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, BOOL(0)).map_err(e("streams"))?;
            reader.SetStreamSelection(vs, BOOL(1)).map_err(e("video stream"))?;
            let mt = MFCreateMediaType().map_err(e("media type"))?;
            mt.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(e("media type"))?;
            mt.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32).map_err(e("media type"))?;
            reader.SetCurrentMediaType(vs, None, &mt).map_err(e("RGB32 output"))?;
            let cur = reader.GetCurrentMediaType(vs).map_err(e("output type"))?;
            let fs = cur.GetUINT64(&MF_MT_FRAME_SIZE).map_err(e("frame size"))?;
            let (w, h) = ((fs >> 32) as usize, (fs & 0xffff_ffff) as usize);
            // a negative stride means bottom-up rows
            let stride = cur.GetUINT32(&MF_MT_DEFAULT_STRIDE).map(|s| s as i32).unwrap_or((w * 4) as i32);
            let frame_secs = cur
                .GetUINT64(&MF_MT_FRAME_RATE)
                .ok()
                .map(|r| ((r >> 32) as f32, (r & 0xffff_ffff) as f32))
                .filter(|(n, d)| *n > 0.0 && *d > 0.0)
                .map_or(1.0 / 60.0, |(n, d)| d / n);
            let mut frames = 0u64;
            loop {
                let mut flags = 0u32;
                let mut sample: Option<IMFSample> = None;
                reader.ReadSample(vs, 0, None, Some(&mut flags), None, Some(&mut sample)).map_err(e("read frame"))?;
                if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                    if frames == 0 {
                        return Err("the video has no frames".into());
                    }
                    reader.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from(0i64)).map_err(e("loop"))?;
                    continue;
                }
                let Some(sample) = sample else { continue };
                let secs = sample.GetSampleDuration().ok().filter(|d| *d > 0).map_or(frame_secs, |d| d as f32 / 1e7);
                let buf = sample.ConvertToContiguousBuffer().map_err(e("frame buffer"))?;
                // Lock2D reads a GPU frame in place; Lock would first copy it into one more buffer
                let img = if let Ok(b2) = buf.cast::<IMF2DBuffer>() {
                    let (mut scan0, mut pitch) = (std::ptr::null_mut(), 0i32);
                    b2.Lock2D(&mut scan0, &mut pitch).map_err(e("frame buffer"))?;
                    // scan0 is the top row; bottom-up rows (pitch < 0) start (h - 1) rows before it
                    let start = if pitch < 0 { scan0.offset((h as isize - 1) * pitch as isize) } else { scan0 };
                    let len = pitch.unsigned_abs() as usize * (h - 1) + w * 4;
                    let img = bgrx_to_image(std::slice::from_raw_parts(start, len), w, h, pitch);
                    let _ = b2.Unlock2D();
                    img
                } else {
                    let mut ptr = std::ptr::null_mut();
                    let mut len = 0u32;
                    buf.Lock(&mut ptr, None, Some(&mut len)).map_err(e("frame buffer"))?;
                    let img = bgrx_to_image(std::slice::from_raw_parts(ptr, len as usize), w, h, stride);
                    let _ = buf.Unlock();
                    img
                };
                let img = img.ok_or("the frame does not match the video size")?;
                frames += 1;
                if tx.send((img, secs.clamp(0.004, 0.25))).is_err() {
                    return Ok(());
                }
            }
        };
        let r = run();
        let _ = MFShutdown();
        if com {
            CoUninitialize();
        }
        r
    }
}

/// A D3D11 device (with video support) for Media Foundation to decode on.
#[cfg(windows)]
unsafe fn dxgi_manager() -> windows::core::Result<windows::Win32::Media::MediaFoundation::IMFDXGIDeviceManager> {
    use windows::core::Interface;
    use windows::Win32::Foundation::{E_FAIL, HMODULE};
    use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
    use windows::Win32::Graphics::Direct3D11::*;
    use windows::Win32::Media::MediaFoundation::MFCreateDXGIDeviceManager;
    let mut dev = None;
    let flags = D3D11_CREATE_DEVICE_VIDEO_SUPPORT | D3D11_CREATE_DEVICE_BGRA_SUPPORT;
    D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), flags, None, D3D11_SDK_VERSION, Some(&mut dev), None, None)?;
    let dev: ID3D11Device = dev.ok_or(windows::core::Error::from(E_FAIL))?;
    // Media Foundation uses the device from its own threads
    let _ = dev.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
    let (mut token, mut mgr) = (0u32, None);
    MFCreateDXGIDeviceManager(&mut token, &mut mgr)?;
    let mgr = mgr.ok_or(windows::core::Error::from(E_FAIL))?;
    mgr.ResetDevice(&dev, token)?;
    Ok(mgr)
}

#[cfg(not(windows))]
pub fn play(_: &Path, _: SyncSender<(ColorImage, f32)>) -> Result<(), String> {
    Err("video backgrounds need Windows Media Foundation".into())
}

/// Media Foundation RGB32 (B, G, R, X per pixel; bottom-up when `stride` < 0) to an opaque, upright image.
pub fn bgrx_to_image(data: &[u8], w: usize, h: usize, stride: i32) -> Option<ColorImage> {
    let row = stride.unsigned_abs() as usize;
    if w == 0 || h == 0 || row < w * 4 || data.len() < row * (h - 1) + w * 4 {
        return None;
    }
    let mut pixels = vec![Color32::BLACK; w * h];
    // slice zips (not extend) so the compiler vectorizes the B,G,R swap: this runs for every pixel at 60 fps
    for (y, out) in pixels.chunks_exact_mut(w).enumerate() {
        let src = if stride < 0 { h - 1 - y } else { y };
        for (d, p) in out.iter_mut().zip(data[src * row..src * row + w * 4].chunks_exact(4)) {
            *d = Color32::from_rgb(p[2], p[1], p[0]);
        }
    }
    Some(ColorImage { size: [w, h], pixels })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgb32_rows_and_channels_come_out_upright_rgba() {
        // 1x2: memory row 0 is blue-ish (B=200), row 1 red-ish (R=200), 4 padding bytes per row
        let data = [200, 0, 10, 0, 9, 9, 9, 9, 10, 0, 200, 0, 9, 9, 9, 9];
        let down = bgrx_to_image(&data, 1, 2, 8).unwrap();
        assert_eq!(down.pixels, vec![Color32::from_rgb(10, 0, 200), Color32::from_rgb(200, 0, 10)]);
        let up = bgrx_to_image(&data, 1, 2, -8).unwrap();
        assert_eq!(up.pixels, vec![Color32::from_rgb(200, 0, 10), Color32::from_rgb(10, 0, 200)]);
        assert!(bgrx_to_image(&data[..10], 1, 2, 8).is_none());
    }
}
