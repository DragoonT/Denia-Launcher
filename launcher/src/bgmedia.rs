//! Animated launcher backgrounds: GIF, MP4 video (Windows Media Foundation, see video.rs) and
//! any still frame. Closing or pausing never stops the launcher.
//!
//! Decoding runs off the UI thread. GIF frames are uploaded to the GPU once; a video keeps one
//! texture and overwrites it with each new frame.

use egui::{ColorImage, Context, TextureHandle};
use image::AnimationDecoder;
use std::io::Cursor;
use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// A video or GIF extension the Settings file picker accepts.
pub fn is_media_path(p: &str) -> bool {
    matches!(
        Path::new(p).extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref(),
        Some("gif" | "mp4" | "webm" | "mov" | "mkv" | "avi")
    )
}

pub fn is_gif_path(p: &str) -> bool {
    Path::new(p)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("gif"))
}

pub fn is_video_path(p: &str) -> bool {
    is_media_path(p) && !is_gif_path(p)
}

pub struct Player {
    inner: Inner,
}

enum Inner {
    Loading { rx: mpsc::Receiver<Result<Decoded, String>> },
    Ready(Ready),
    /// A video, decoded frame by frame on its own thread (only a few frames are ever queued).
    Stream(Stream),
    Failed,
}

struct Stream {
    key: String,
    rx: mpsc::Receiver<(ColorImage, f32)>,
    tex: Option<TextureHandle>,
    next: Option<(ColorImage, f32)>,
    size: [usize; 2],
    lum: f32,
    delay: f32,
    accum: f32,
    last: Instant,
    shown: u32,
}

impl Stream {
    fn start(key: &str) -> Self {
        // a few frames of slack hide the seek back to the start when the video loops
        let (tx, rx) = mpsc::sync_channel(2);
        let k = key.to_string();
        // a thread that ends (or cannot start) drops tx: tick() then shows nothing and the still stays up
        let _ = std::thread::Builder::new().name("denia-bg-video".into()).spawn(move || {
            let r = crate::video::play(std::path::Path::new(&k), tx);
            if let Err(e) = r {
                eprintln!("[Background] {k}: {e}");
            }
        });
        Self { key: key.into(), rx, tex: None, next: None, size: [1, 1], lum: 128.0, delay: 1.0 / 60.0, accum: 0.0, last: Instant::now(), shown: 0 }
    }

    fn tick(&mut self, ctx: &Context, playing: bool) -> Option<(TextureHandle, [usize; 2], f32)> {
        let dt = self.last.elapsed().as_secs_f32().min(0.1);
        self.last = Instant::now();
        if self.tex.is_none() {
            match self.rx.try_recv() {
                Ok((img, d)) => {
                    self.size = img.size;
                    self.lum = lum_of_color(&img);
                    self.delay = d;
                    self.tex = Some(ctx.load_texture(format!("bgmedia:{}", self.key), img, egui::TextureOptions::LINEAR));
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(16));
                    return None;
                }
                Err(mpsc::TryRecvError::Disconnected) => return None,
            }
        } else if playing {
            self.accum += dt;
            if self.next.is_none() {
                self.next = self.rx.try_recv().ok();
            }
            if self.accum >= self.delay {
                if let Some((img, d)) = self.next.take() {
                    self.accum = (self.accum - self.delay).min(self.delay);
                    self.delay = d;
                    if let Some(t) = self.tex.as_mut() {
                        // same size every frame: overwrite the texture in place instead of reallocating it
                        t.set_partial([0, 0], img, egui::TextureOptions::LINEAR);
                        self.shown += 1;
                    }
                }
            }
            ctx.request_repaint_after(Duration::from_secs_f32((self.delay - self.accum).clamp(0.002, 0.05)));
        }
        self.tex.clone().map(|t| (t, self.size, self.lum))
    }
}

fn lum_of_color(img: &ColorImage) -> f32 {
    let step = (img.pixels.len() / 1024).max(1);
    let (mut sum, mut n) = (0f64, 0f64);
    for p in img.pixels.iter().step_by(step) {
        sum += (p.r() as f64 * 299.0 + p.g() as f64 * 587.0 + p.b() as f64 * 114.0) / 1000.0;
        n += 1.0;
    }
    if n > 0.0 { (sum / n) as f32 } else { 128.0 }
}

struct Decoded {
    key: String,
    size: [usize; 2],
    lum: f32,
    frames: Vec<(ColorImage, f32)>,
}

struct Ready {
    key: String,
    frames: Vec<ReadyFrame>,
    size: [usize; 2],
    lum: f32,
    idx: usize,
    accum: f32,
    last: Instant,
}

struct ReadyFrame {
    delay: f32,
    tex: Option<TextureHandle>,
    image: Option<ColorImage>,
}

impl Player {
    /// Start decoding on a background thread. `tick` uploads textures once the result is ready.
    pub fn begin(path: &str, max_side: u32) -> Result<Self, String> {
        if path.trim().is_empty() {
            return Err("no media file".into());
        }
        if is_video_path(path) {
            return Ok(Self { inner: Inner::Stream(Stream::start(path)) });
        }
        let path_s = path.to_string();
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("denia-bg-decode".into())
            .spawn(move || {
                let r = decode_media(&path_s, max_side);
                let _ = tx.send(r);
            })
            .map_err(|e| format!("could not start background decoder: {e}"))?;
        Ok(Self { inner: Inner::Loading { rx } })
    }

    /// Advance when `playing`. Returns None while the background decode is still running.
    pub fn tick(&mut self, ctx: &Context, playing: bool) -> Option<(TextureHandle, [usize; 2], f32)> {
        let _span = crate::prof::span("gif_tick");
        if let Inner::Stream(s) = &mut self.inner {
            return s.tick(ctx, playing);
        }
        if let Inner::Loading { rx } = &mut self.inner {
            match rx.try_recv() {
                Ok(Ok(decoded)) => self.inner = Inner::Ready(Ready::from_decoded(decoded)),
                Ok(Err(_)) | Err(mpsc::TryRecvError::Disconnected) => {
                    self.inner = Inner::Failed;
                    return None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(16));
                    return None;
                }
            }
        }
        let Inner::Ready(ready) = &mut self.inner else { return None };
        ready.ensure_uploaded(ctx);
        let dt = ready.last.elapsed().as_secs_f32().min(0.1);
        ready.last = Instant::now();
        if playing && ready.frames.len() > 1 {
            ready.accum += dt;
            let mut guard = 0;
            while guard < ready.frames.len() {
                let d = ready.frames[ready.idx].delay;
                if ready.accum < d {
                    break;
                }
                ready.accum -= d;
                ready.idx = (ready.idx + 1) % ready.frames.len();
                guard += 1;
            }
            let remain = (ready.frames[ready.idx].delay - ready.accum).clamp(0.008, 0.25);
            ctx.request_repaint_after(Duration::from_secs_f32(remain));
        }
        let tex = ready.frames[ready.idx].tex.clone()?;
        Some((tex, ready.size, ready.lum))
    }

    pub fn current(&self) -> Option<(TextureHandle, [usize; 2], f32)> {
        match &self.inner {
            Inner::Ready(r) => r.frames.get(r.idx).and_then(|f| f.tex.clone()).map(|t| (t, r.size, r.lum)),
            Inner::Stream(s) => s.tex.clone().map(|t| (t, s.size, s.lum)),
            _ => None,
        }
    }
}

impl Ready {
    fn from_decoded(d: Decoded) -> Self {
        let frames = d
            .frames
            .into_iter()
            .map(|(image, delay)| ReadyFrame { delay, tex: None, image: Some(image) })
            .collect();
        Self { key: d.key, frames, size: d.size, lum: d.lum, idx: 0, accum: 0.0, last: Instant::now() }
    }

    fn ensure_uploaded(&mut self, ctx: &Context) {
        if self.frames.iter().all(|f| f.tex.is_some()) {
            return;
        }
        let _span = crate::prof::span("gif_upload_all");
        for (i, f) in self.frames.iter_mut().enumerate() {
            if f.tex.is_none() {
                if let Some(img) = f.image.take() {
                    f.tex = Some(ctx.load_texture(format!("{}:{i}", self.key), img, crate::theme::tex_opts()));
                }
            }
        }
    }
}

fn decode_media(path: &str, max_side: u32) -> Result<Decoded, String> {
    if is_gif_path(path) {
        decode_gif(path, max_side)
    } else {
        decode_still(path, max_side)
    }
}

fn still_bytes(path: &str) -> Result<(String, Vec<u8>), String> {
    let key = path.trim();
    let key = if key.is_empty() { crate::theme::builtin::BG_DEFAULT } else { key };
    if let Some(bytes) = crate::theme::builtin::background(key) {
        return Ok((key.to_string(), bytes.to_vec()));
    }
    let bytes = std::fs::read(key).map_err(|e| format!("could not read {}: {e}", Path::new(key).display()))?;
    Ok((key.to_string(), bytes))
}

fn scale_rgba(mut img: image::RgbaImage, max_side: u32) -> image::RgbaImage {
    if img.width() > max_side || img.height() > max_side {
        let k = max_side as f32 / img.width().max(img.height()) as f32;
        let (nw, nh) = (((img.width() as f32 * k) as u32).max(1), ((img.height() as f32 * k) as u32).max(1));
        img = image::imageops::resize(&img, nw, nh, image::imageops::FilterType::Triangle);
    }
    img
}

fn luma_of(img: &image::RgbaImage) -> f32 {
    let small = image::imageops::resize(img, 32, 32, image::imageops::FilterType::Triangle);
    let mut lum_sum = 0f64;
    let mut lum_n = 0f64;
    for p in small.pixels() {
        lum_sum += (p[0] as f64 * 299.0 + p[1] as f64 * 587.0 + p[2] as f64 * 114.0) / 1000.0;
        lum_n += 1.0;
    }
    if lum_n > 0.0 { (lum_sum / lum_n) as f32 } else { 128.0 }
}

fn decode_still(path: &str, max_side: u32) -> Result<Decoded, String> {
    let (key, bytes) = still_bytes(path)?;
    let img = image::load_from_memory(&bytes).map_err(|e| format!("could not decode image: {e}"))?.to_rgba8();
    let img = scale_rgba(img, max_side.max(1));
    let size = [img.width() as usize, img.height() as usize];
    let lum = luma_of(&img);
    let image = crate::theme::color_image(size[0], size[1], &img.into_raw());
    Ok(Decoded { key: format!("bgmedia:{key}"), size, lum, frames: vec![(image, 1.0)] })
}

fn decode_gif(path: &str, max_side: u32) -> Result<Decoded, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("could not read {}: {e}", Path::new(path).display()))?;
    let dec = image::codecs::gif::GifDecoder::new(Cursor::new(bytes)).map_err(|e| format!("not a playable GIF: {e}"))?;
    let raw = dec.into_frames().collect_frames().map_err(|e| format!("could not read GIF frames: {e}"))?;
    if raw.is_empty() {
        return Err("the GIF has no frames".into());
    }
    let mut frames = Vec::with_capacity(raw.len().min(180));
    let mut size = [1usize, 1];
    let mut lum_sum = 0f64;
    let mut lum_n = 0f64;
    for (i, f) in raw.into_iter().take(180).enumerate() {
        let delay = f.delay();
        let (num, den) = delay.numer_denom_ms();
        let mut secs = if den == 0 { 0.08 } else { (num as f32 / den as f32) / 1000.0 };
        if secs < 0.02 {
            secs = 0.08;
        }
        let img = scale_rgba(f.into_buffer(), max_side);
        if i == 0 {
            size = [img.width() as usize, img.height() as usize];
        }
        if i == 0 || i % 8 == 0 {
            let small = image::imageops::resize(&img, 32, 32, image::imageops::FilterType::Triangle);
            for p in small.pixels() {
                lum_sum += (p[0] as f64 * 299.0 + p[1] as f64 * 587.0 + p[2] as f64 * 114.0) / 1000.0;
                lum_n += 1.0;
            }
        }
        let image = crate::theme::color_image(size[0], size[1], &img.into_raw());
        frames.push((image, secs));
    }
    let lum = if lum_n > 0.0 { (lum_sum / lum_n) as f32 } else { 128.0 };
    Ok(Decoded { key: format!("bgmedia:{path}"), size, lum, frames })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait_frames(p: &mut Player, ctx: &Context, n: u32) -> (TextureHandle, [usize; 2]) {
        let t0 = Instant::now();
        loop {
            let r = p.tick(ctx, true);
            let shown = match &p.inner { Inner::Stream(s) => s.shown, _ => panic!("not a video") };
            if let Some((t, sz, _)) = r.filter(|_| shown >= n) {
                return (t, sz);
            }
            assert!(t0.elapsed().as_secs() < 60, "only {shown} frames");
            std::thread::sleep(Duration::from_millis(4));
        }
    }

    /// Mean RGB of each horizontal quarter (top to bottom), as ffmpeg gives for frame 0 of the asset.
    fn quarters(img: &ColorImage) -> Vec<[f32; 3]> {
        let [w, h] = img.size;
        (0..4).map(|q| {
            let mut s = [0f64; 3];
            let rows = (q * h / 4)..((q + 1) * h / 4);
            let n = (rows.len() * w) as f64;
            for y in rows {
                for p in &img.pixels[y * w..(y + 1) * w] {
                    s[0] += p.r() as f64; s[1] += p.g() as f64; s[2] += p.b() as f64;
                }
            }
            [(s[0] / n) as f32, (s[1] / n) as f32, (s[2] / n) as f32]
        }).collect()
    }

    #[cfg(windows)]
    #[test]
    fn builtin_videos_play_upright_with_true_colours_at_full_size() {
        let refs = [
            ("builtin:denia-banner.mp4", [1920, 1056], [[98.0, 78.0, 92.0], [133.0, 117.0, 135.0], [158.0, 136.0, 157.0], [155.0, 122.0, 150.0]]),
            ("builtin:denia-convene.mp4", [1920, 1040], [[236.0, 217.0, 250.0], [224.0, 208.0, 248.0], [223.0, 201.0, 248.0], [211.0, 193.0, 245.0]]),
        ];
        for (key, size, want) in refs {
            let (tx, rx) = mpsc::sync_channel(1);
            let k = key.to_string();
            std::thread::spawn(move || crate::video::play(std::path::Path::new(&k), tx).unwrap());
            let (first, secs) = rx.recv_timeout(Duration::from_secs(30)).expect("no first frame");
            assert_eq!(first.size, size, "{key}");
            assert!((secs - 1.0 / 60.0).abs() < 0.002, "{key}: {secs}s per frame, not 60 fps");
            for (got, want) in quarters(&first).iter().zip(want) {
                for c in 0..3 {
                    assert!((got[c] - want[c]).abs() < 14.0, "{key}: quarters {:?} vs {want:?}", quarters(&first));
                }
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn video_player_advances_while_playing_and_holds_still_when_stopped() {
        let ctx = Context::default();
        let mut p = Player::begin("builtin:denia-convene.mp4", 1920).unwrap();
        let t0 = Instant::now();
        let (_, sz) = wait_frames(&mut p, &ctx, 30);
        assert_eq!(sz, [1920, 1040]);
        let shown = |p: &Player| match &p.inner { Inner::Stream(s) => s.shown, _ => unreachable!() };
        let n = shown(&p);
        let t1 = Instant::now();
        for _ in 0..40 {
            let _ = p.tick(&ctx, false);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(shown(&p), n, "stopped: the picture must not move");
        eprintln!("30 frames after {:?}, held for {:?}", t1 - t0, t1.elapsed());
    }
}
