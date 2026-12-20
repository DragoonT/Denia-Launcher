//! Colours, fonts and icons taken from the original launcher's style.css.

use egui::{Color32, FontData, FontDefinitions, FontFamily, FontId};
use std::collections::HashMap;
use std::sync::Arc;

/// CSS rgba(): premultiplied in gamma space like the browser (egui's own
/// from_rgba_unmultiplied premultiplies in linear space, which makes faint lines too bright).
pub fn rgba(r: u8, g: u8, b: u8, a: f32) -> Color32 {
    let a = a.clamp(0.0, 1.0);
    let m = |c: u8| (c as f32 * a).round() as u8;
    Color32::from_rgba_premultiplied(m(r), m(g), m(b), (a * 255.0).round() as u8)
}
pub fn white(a: f32) -> Color32 {
    rgba(255, 255, 255, a)
}

/// Denia logo pink: the median of the pink hair pixels in denia-launcher-icon.png (#F3AFD3).
/// Dark text (#1B1419) reads on it at ~10:1, white only ~1.8:1.
pub const ACCENT: Color32 = Color32::from_rgb(0xf3, 0xaf, 0xd3);
pub const ACCENT_HOVER: Color32 = Color32::from_rgb(0xf8, 0xc4, 0xe0);
pub const TEXT: Color32 = Color32::from_rgb(0xea, 0xf0, 0xff);
pub const BG_DARK: Color32 = Color32::from_rgb(0x0b, 0x0f, 0x1a);
pub const LOG_INFO: Color32 = Color32::from_rgb(0xcf, 0xd8, 0xdc);
pub const LOG_OK: Color32 = Color32::from_rgb(0x4d, 0xff, 0x88);
pub const LOG_WARN: Color32 = Color32::from_rgb(0xff, 0xcc, 0x00);
pub const LOG_ERR: Color32 = Color32::from_rgb(0xff, 0x4d, 0x4d);
pub const DANGER: Color32 = Color32::from_rgb(0xe5, 0x39, 0x35);
pub const DANGER_HOVER: Color32 = Color32::from_rgb(0xd3, 0x2f, 0x2f);

/// The page text uses the system UI font (Segoe UI on Windows); Chrome gives buttons and
/// inputs Arial. Both are read from the system at start, nothing is bundled.
pub fn seg(px: f32) -> FontId {
    FontId::new(px, FontFamily::Name("seg".into()))
}
pub fn seg_b(px: f32) -> FontId {
    FontId::new(px, FontFamily::Name("segb".into()))
}
pub fn ari(px: f32) -> FontId {
    FontId::new(px, FontFamily::Name("ari".into()))
}
pub fn ari_b(px: f32) -> FontId {
    FontId::new(px, FontFamily::Name("arib".into()))
}
pub fn mono(px: f32) -> FontId {
    FontId::new(px, FontFamily::Monospace)
}

fn first_existing(cands: &[&str]) -> Option<Vec<u8>> {
    cands.iter().find_map(|p| std::fs::read(p).ok())
}

pub fn install_fonts(ctx: &egui::Context) {
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
    let w = |f: &str| format!(r"{windir}\Fonts\{f}");
    let l = |f: &str| f.to_string();
    let faces: Vec<(&str, Vec<String>)> = vec![
        ("seg", vec![w("segoeui.ttf"), l("/usr/share/fonts/truetype/sand-box/custom/Selawik/selawk.ttf")]),
        ("segb", vec![w("segoeuib.ttf"), l("/usr/share/fonts/truetype/sand-box/custom/Selawik/selawkb.ttf")]),
        ("ariblk", vec![w("ariblk.ttf"), w("arialbd.ttf"), l("/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf")]),
        ("ari", vec![w("arial.ttf"), l("/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf"), l("/usr/share/fonts/liberation-sans/LiberationSans-Regular.ttf")]),
        ("arib", vec![w("arialbd.ttf"), l("/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf"), l("/usr/share/fonts/liberation-sans/LiberationSans-Bold.ttf")]),
        // the file editor: ccl-manager's default "Cascadia Mono", then Consolas
        ("cascadia", vec![w("CascadiaMono.ttf"), w("CascadiaCode.ttf"), w("consola.ttf"), l("/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf")]),
        ("mono", vec![w("consola.ttf"), l("/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf")]),
        // fallbacks for Thai, Chinese (Simplified, Traditional), Japanese, Korean and symbols
        // (one font per script: each Windows font only covers some of them)
        ("thai", vec![w("LeelawUI.ttf"), w("leelawui.ttf"), w("tahoma.ttf"), l("/usr/share/fonts/truetype/noto/NotoSansThai-Regular.ttf"), l("/usr/share/fonts/truetype/tlwg/Loma.ttf")]),
        // Traditional Chinese glyphs that the Simplified Chinese fonts lack
        ("zh-tw", vec![w("msjh.ttc"), w("mingliu.ttc")]),
        ("zh", vec![w("msyh.ttc"), w("simsun.ttc"), l("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"), l("/usr/share/fonts/truetype/wqy/wqy-microhei.ttc"), l("/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf")]),
        ("ja", vec![w("YuGothM.ttc"), w("meiryo.ttc"), w("msgothic.ttc")]),
        ("ko", vec![w("malgun.ttf"), w("gulim.ttc")]),
        ("indic", vec![w("Nirmala.ttc"), w("Nirmala.ttf")]),
        ("sym", vec![w("seguisym.ttf"), l("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf")]),
    ];
    let mut defs = FontDefinitions::default();
    let mut have: HashMap<&str, bool> = HashMap::new();
    for (name, paths) in &faces {
        let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
        if let Some(bytes) = first_existing(&refs) {
            defs.font_data.insert((*name).into(), Arc::new(FontData::from_owned(bytes)));
            have.insert(name, true);
        }
    }
    let fallbacks: Vec<String> = ["thai", "zh", "zh-tw", "ja", "ko", "indic", "sym"].iter().filter(|n| have.contains_key(*n)).map(|s| s.to_string()).collect();
    let builtin = defs.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let chain = |primary: &[&str]| -> Vec<String> {
        let mut v: Vec<String> = primary.iter().filter(|n| have.contains_key(*n)).map(|s| s.to_string()).collect();
        v.extend(fallbacks.iter().cloned());
        v.extend(builtin.iter().cloned());
        v
    };
    defs.families.insert(FontFamily::Name("seg".into()), chain(&["seg"]));
    defs.families.insert(FontFamily::Name("segb".into()), chain(&["segb", "seg"]));
    defs.families.insert(FontFamily::Name("ari".into()), chain(&["ari"]));
    defs.families.insert(FontFamily::Name("arib".into()), chain(&["arib", "ari"]));
    defs.families.insert(FontFamily::Name("ariblk".into()), chain(&["ariblk", "arib"]));
    defs.families.insert(FontFamily::Proportional, chain(&["seg"]));
    defs.families.insert(FontFamily::Name("ide".into()), chain(&["cascadia", "mono"]));
    let mut m = chain(&["mono"]);
    m.extend(defs.families.get(&FontFamily::Monospace).cloned().unwrap_or_default());
    defs.families.insert(FontFamily::Monospace, m);
    ctx.set_fonts(defs);
}

// Icons from the original's inline SVGs, drawn white and tinted when painted.
pub const ICON_GEAR: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#fff" d="M19.14,12.94a7.07,7.07,0,0,0,.05-.94,7.07,7.07,0,0,0-.05-.94l2.11-1.65a.5.5,0,0,0,.12-.66l-2-3.46a.5.5,0,0,0-.61-.21l-2.49,1a6.93,6.93,0,0,0-1.63-.94l-.38-2.65A.5.5,0,0,0,13.72,2H10.28a.5.5,0,0,0-.49.42L9.41,5.07a6.93,6.93,0,0,0-1.63.94l-2.49-1a.5.5,0,0,0-.61.21l-2,3.46a.5.5,0,0,0,.12.66L4.91,11.06a7.07,7.07,0,0,0-.05.94,7.07,7.07,0,0,0,.05.94L2.8,14.59a.5.5,0,0,0-.12.66l2,3.46a.5.5,0,0,0,.61.21l2.49-1a6.93,6.93,0,0,0,1.63.94l.38,2.65a.5.5,0,0,0,.49.42h3.44a.5.5,0,0,0,.49-.42l.38-2.65a6.93,6.93,0,0,0,1.63-.94l2.49,1a.5.5,0,0,0,.61-.21l2-3.46a.5.5,0,0,0-.12-.66ZM12,15.5A3.5,3.5,0,1,1,15.5,12,3.5,3.5,0,0,1,12,15.5Z"/></svg>"##;
pub const ICON_LIST: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#fff" d="M4 4h16v2H4zm0 7h16v2H4zm0 7h10v2H4z"/></svg>"##;
pub const ICON_MIN: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect fill="#fff" x="5" y="11" width="14" height="2" rx="1" ry="1"/></svg>"##;
pub const ICON_CLOSE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g stroke="#fff" stroke-width="2" stroke-linecap="round"><line x1="18" y1="6" x2="6" y2="18"/><line x1="6" y1="6" x2="18" y2="18"/></g></svg>"##;
pub const ICON_PLAY: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#fff" d="M6.5 5.5v13a1 1 0 0 0 1.5.86l10.5-6.5a1 1 0 0 0 0-1.72L8 4.64A1 1 0 0 0 6.5 5.5z"/></svg>"##;
pub const ICON_PAUSE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect fill="#fff" x="6" y="5" width="4" height="14" rx="1"/><rect fill="#fff" x="14" y="5" width="4" height="14" rx="1"/></svg>"##;
pub const ICON_CHEVRON_RIGHT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="none" stroke="#fff" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" d="M9.5 5.5 16 12l-6.5 6.5"/></svg>"##;
pub const ICON_GITHUB: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#fff" d="M12 .297c-6.63 0-12 5.373-12 12 0 5.303 3.438 9.8 8.205 11.385.6.113.82-.258.82-.577 0-.285-.01-1.04-.015-2.04-3.338.724-4.042-1.61-4.042-1.61C4.422 18.07 3.633 17.7 3.633 17.7c-1.087-.744.084-.729.084-.729 1.205.084 1.838 1.236 1.838 1.236 1.07 1.835 2.809 1.305 3.495.998.108-.776.417-1.305.76-1.605-2.665-.3-5.466-1.332-5.466-5.93 0-1.31.465-2.38 1.235-3.22-.135-.303-.54-1.523.105-3.176 0 0 1.005-.322 3.3 1.23.96-.267 1.98-.399 3-.405 1.02.006 2.04.138 3 .405 2.28-1.552 3.285-1.23 3.285-1.23.645 1.653.24 2.873.12 3.176.765.84 1.23 1.91 1.23 3.22 0 4.61-2.805 5.625-5.475 5.92.42.36.81 1.096.81 2.22 0 1.606-.015 2.896-.015 3.286 0 .315.21.69.825.57C20.565 22.092 24 17.592 24 12.297c0-6.627-5.373-12-12-12"/></svg>"##;
pub const ICON_DOWNLOAD: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#fff" d="M5 20h14v-2H5v2zM19 9h-4V3H9v6H5l7 7 7-7z"/></svg>"##;
/// Discord logo (Simple Icons, CC0).
pub const ICON_DISCORD: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#fff" d="M20.317 4.3698a19.7913 19.7913 0 00-4.8851-1.5152.0741.0741 0 00-.0785.0371c-.211.3753-.4447.8648-.6083 1.2495-1.8447-.2762-3.68-.2762-5.4868 0-.1636-.3933-.4058-.8742-.6177-1.2495a.077.077 0 00-.0785-.037 19.7363 19.7363 0 00-4.8852 1.515.0699.0699 0 00-.0321.0277C.5334 9.0458-.319 13.5799.0992 18.0578a.0824.0824 0 00.0312.0561c2.0528 1.5076 4.0413 2.4228 5.9929 3.0294a.0777.0777 0 00.0842-.0276c.4616-.6304.8731-1.2952 1.226-1.9942a.076.076 0 00-.0416-.1057c-.6528-.2476-1.2743-.5495-1.8722-.8923a.077.077 0 01-.0076-.1277c.1258-.0943.2517-.1923.3718-.2914a.0743.0743 0 01.0776-.0105c3.9278 1.7933 8.18 1.7933 12.0614 0a.0739.0739 0 01.0785.0095c.1202.099.246.1981.3728.2924a.077.077 0 01-.0066.1276 12.2986 12.2986 0 01-1.873.8914.0766.0766 0 00-.0407.1067c.3604.698.7719 1.3628 1.225 1.9932a.076.076 0 00.0842.0286c1.961-.6067 3.9495-1.5219 6.0023-3.0294a.077.077 0 00.0313-.0552c.5004-5.177-.8382-9.6739-3.5485-13.6604a.061.061 0 00-.0312-.0286zM8.02 15.3312c-1.1825 0-2.1569-1.0857-2.1569-2.419 0-1.3332.9555-2.4189 2.157-2.4189 1.2108 0 2.1757 1.0952 2.1568 2.419 0 1.3332-.9555 2.4189-2.1569 2.4189zm7.9748 0c-1.1825 0-2.1569-1.0857-2.1569-2.419 0-1.3332.9554-2.4189 2.1569-2.4189 1.2108 0 2.1757 1.0952 2.1568 2.419 0 1.3332-.946 2.4189-2.1568 2.4189Z"/></svg>"##;
/// Instagram logo (Simple Icons, CC0).
pub const ICON_INSTAGRAM: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#fff" d="M7.0301.084c-1.2768.0602-2.1487.264-2.911.5634-.7888.3075-1.4575.72-2.1228 1.3877-.6652.6677-1.075 1.3368-1.3802 2.127-.2954.7638-.4956 1.6365-.552 2.914-.0564 1.2775-.0689 1.6882-.0626 4.947.0062 3.2586.0206 3.6671.0825 4.9473.061 1.2765.264 2.1482.5635 2.9107.308.7889.72 1.4573 1.388 2.1228.6679.6655 1.3365 1.0743 2.1285 1.38.7632.295 1.6361.4961 2.9134.552 1.2773.056 1.6884.069 4.9462.0627 3.2578-.0062 3.668-.0207 4.9478-.0814 1.28-.0607 2.147-.2652 2.9098-.5633.7889-.3086 1.4578-.72 2.1228-1.3881.665-.6682 1.0745-1.3378 1.3795-2.1284.2957-.7632.4966-1.636.552-2.9124.056-1.2809.0692-1.6898.063-4.948-.0063-3.2583-.021-3.6668-.0817-4.9465-.0607-1.2797-.264-2.1487-.5633-2.9117-.3084-.7889-.72-1.4568-1.3876-2.1228C21.2982 1.33 20.628.9208 19.8378.6165 19.074.321 18.2017.1197 16.9244.0645 15.6471.0093 15.236-.005 11.977.0014 8.718.0076 8.31.0215 7.0301.0839m.1402 21.6932c-1.17-.0509-1.8053-.2453-2.2287-.408-.5606-.216-.96-.4771-1.3819-.895-.422-.4178-.6811-.8186-.9-1.378-.1644-.4234-.3624-1.058-.4171-2.228-.0595-1.2645-.072-1.6442-.079-4.848-.007-3.2037.0053-3.583.0607-4.848.05-1.169.2456-1.805.408-2.2282.216-.5613.4762-.96.895-1.3816.4188-.4217.8184-.6814 1.3783-.9003.423-.1651 1.0575-.3614 2.227-.4171 1.2655-.06 1.6447-.072 4.848-.079 3.2033-.007 3.5835.005 4.8495.0608 1.169.0508 1.8053.2445 2.228.408.5608.216.96.4754 1.3816.895.4217.4194.6816.8176.9005 1.3787.1653.4217.3617 1.056.4169 2.2263.0602 1.2655.0739 1.645.0796 4.848.0058 3.203-.0055 3.5834-.061 4.848-.051 1.17-.245 1.8055-.408 2.2294-.216.5604-.4763.96-.8954 1.3814-.419.4215-.8181.6811-1.3783.9-.4224.1649-1.0577.3617-2.2262.4174-1.2656.0595-1.6448.072-4.8493.079-3.2045.007-3.5825-.006-4.848-.0608M16.953 5.5864A1.44 1.44 0 1 0 18.39 4.144a1.44 1.44 0 0 0-1.437 1.4424M5.8385 12.012c.0067 3.4032 2.7706 6.1557 6.173 6.1493 3.4026-.0065 6.157-2.7701 6.1506-6.1733-.0065-3.4032-2.771-6.1565-6.174-6.1498-3.403.0067-6.156 2.771-6.1496 6.1738M8 12.0077a4 4 0 1 1 4.008 3.9921A3.9996 3.9996 0 0 1 8 12.0077"/></svg>"##;
/// Facebook logo (Simple Icons, CC0).
pub const ICON_FACEBOOK: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#fff" d="M9.101 23.691v-7.98H6.627v-3.667h2.474v-1.58c0-4.085 1.848-5.978 5.858-5.978.401 0 .955.042 1.468.103a8.68 8.68 0 0 1 1.141.195v3.325a8.623 8.623 0 0 0-.653-.036 26.805 26.805 0 0 0-.733-.009c-.707 0-1.259.096-1.675.309a1.686 1.686 0 0 0-.679.622c-.258.42-.374.995-.374 1.752v1.297h3.919l-.386 2.103-.287 1.564h-3.246v8.245C19.396 23.238 24 18.179 24 12.044c0-6.627-5.373-12-12-12s-12 5.373-12 12c0 5.628 3.874 10.35 9.101 11.647Z"/></svg>"##;
pub const ICON_MENU: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g stroke="#fff" stroke-width="2" stroke-linecap="round"><line x1="6" y1="7" x2="18" y2="7"/><line x1="6" y1="12" x2="18" y2="12"/><line x1="6" y1="17" x2="18" y2="17"/></g></svg>"##;
pub const ICON_CARET: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#fff" d="M7 10l5 5 5-5z"/></svg>"##;

#[derive(Default)]
pub struct Icons {
    cache: HashMap<(&'static str, u32), egui::TextureHandle>,
}

impl Icons {
    /// A crisp texture of `svg` at `px` logical pixels for the current screen scale.
    pub fn get(&mut self, ctx: &egui::Context, svg: &'static str, px: f32) -> egui::TextureId {
        let size = (px * ctx.pixels_per_point()).round().max(1.0) as u32;
        let key = (svg, size);
        if let Some(t) = self.cache.get(&key) {
            return t.id();
        }
        let tree = resvg::usvg::Tree::from_str(svg, &resvg::usvg::Options::default()).expect("icon svg");
        let mut pm = resvg::tiny_skia::Pixmap::new(size, size).unwrap();
        let s = size as f32 / 24.0;
        resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(s, s), &mut pm.as_mut());
        let img = egui::ColorImage::from_rgba_premultiplied([size as usize, size as usize], pm.data());
        let tex = ctx.load_texture(format!("icon{size}{}", svg.len()), img, tex_opts());
        let id = tex.id();
        self.cache.insert(key, tex);
        id
    }
}

/// Loads an image file into a texture (background, banners).
pub fn load_image(ctx: &egui::Context, path: &std::path::Path) -> Option<(egui::TextureHandle, [usize; 2], f32)> {
    let bytes = std::fs::read(path).ok()?;
    load_image_bytes(ctx, &path.to_string_lossy(), &bytes)
}

/// Decodes an image (file or bundled) into a texture, with its average brightness for the
/// brand colours (the original's averageBrightness: the whole picture, Rec.601 weights).
pub fn load_image_bytes(ctx: &egui::Context, key: &str, bytes: &[u8]) -> Option<(egui::TextureHandle, [usize; 2], f32)> {
    let mut img = image::load_from_memory(bytes).ok()?.to_rgba8();
    // Cap to the GPU limit and a display-sized max so a 2K+ still is not uploaded full-size.
    let max = ctx.input(|i| display_max_side_from(i.max_texture_side, i.screen_rect.size(), i.pixels_per_point));
    if img.width() > max || img.height() > max {
        let k = max as f32 / img.width().max(img.height()) as f32;
        let (nw, nh) = (((img.width() as f32 * k) as u32).max(1), ((img.height() as f32 * k) as u32).max(1));
        img = image::imageops::resize(&img, nw, nh, image::imageops::FilterType::Triangle);
    }
    let (w, h) = (img.width() as usize, img.height() as usize);
    let small = image::imageops::resize(&img, 64, 64, image::imageops::FilterType::Triangle);
    let mut sum = 0f64;
    for p in small.pixels() {
        sum += (p[0] as f64 * 299.0 + p[1] as f64 * 587.0 + p[2] as f64 * 114.0) / 1000.0;
    }
    let ci = color_image(w, h, img.as_raw());
    let tex = ctx.load_texture(key, ci, tex_opts());
    Some((tex, [w, h], (sum / 4096.0) as f32))
}

/// Pictures from the owner's DragoonT/custom-launcher repo, built into the exe so the launcher
/// looks right with no files around it.
pub mod builtin {
    pub const BG_DEFAULT: &str = "builtin:denia-banner";
    /// (settings value, label, bytes)
    pub const BACKGROUNDS: [(&str, &str, &[u8]); 4] = [
        ("builtin:denia-banner", "Denia Banner", include_bytes!("../assets/bg-denia-banner.jpg")),
        ("builtin:denia-convene", "Denia Convene", include_bytes!("../assets/bg-denia-convene.jpg")),
        ("builtin:custom-bg", "Custom", include_bytes!("../assets/bg-custom.jpg")),
        ("builtin:cyrene", "Cyrene", include_bytes!("../assets/bg-cyrene.jpg")),
    ];
    /// Promo slides above Events / Notices / News, 1074x480 (3x the 358x160 card).
    pub const BANNER_DENIA_ANNIV: &[u8] = include_bytes!("../assets/banner-denia-anniv.jpg");
    pub const BANNER_TENEBRIA: &[u8] = include_bytes!("../assets/banner-tenebria.jpg");
    pub const BANNER_DENIA_PEACE: &[u8] = include_bytes!("../assets/banner-denia-peace.jpg");

    /// (video key, 1080p 60 fps H.264 MP4 of the still with the same name, played with Media Foundation)
    pub const VIDEOS: [(&str, &[u8]); 2] = [
        ("builtin:denia-banner.mp4", include_bytes!("../assets/denia-banner.mp4")),
        ("builtin:denia-convene.mp4", include_bytes!("../assets/denia-convene.mp4")),
    ];

    pub fn video(key: &str) -> Option<&'static [u8]> {
        VIDEOS.iter().find(|v| v.0 == key).map(|v| v.1)
    }

    /// The video that goes with a built-in still ("builtin:x" -> "builtin:x.mp4").
    pub fn video_key(image_key: &str) -> Option<String> {
        let k = format!("{image_key}.mp4");
        video(&k).map(|_| k)
    }

    /// The name shown for a built-in key (the key itself when unknown).
    pub fn label(key: &str) -> String {
        BACKGROUNDS.iter().find(|b| b.0 == key).map_or_else(|| key.to_string(), |b| b.1.to_string())
    }

    pub fn background(key: &str) -> Option<&'static [u8]> {
        BACKGROUNDS.iter().find(|b| b.0 == key).map(|b| b.2)
    }
}

/// Linear filtering with mipmaps, so a cover-scaled hero image stays sharp and cheap.
pub fn tex_opts() -> egui::TextureOptions {
    egui::TextureOptions {
        magnification: egui::TextureFilter::Linear,
        minification: egui::TextureFilter::Linear,
        wrap_mode: egui::TextureWrapMode::ClampToEdge,
        mipmap_mode: Some(egui::TextureFilter::Linear),
    }
}

/// Longest texture side: GPU cap, but never bigger than ~1.5x the physical window (min 1920, max 2560).
pub fn display_max_side_from(max_texture_side: usize, screen: egui::Vec2, ppp: f32) -> u32 {
    let tex = (max_texture_side as u32).clamp(1024, 4096);
    let need = (screen.x.max(screen.y) * ppp * 1.5).ceil().max(1920.0) as u32;
    tex.min(need.min(2560))
}

pub fn display_max_side(ctx: &egui::Context) -> u32 {
    ctx.input(|i| display_max_side_from(i.max_texture_side, i.screen_rect.size(), i.pixels_per_point))
}

/// RGBA bytes to an egui image, premultiplied in gamma space like a browser.
pub fn color_image(w: usize, h: usize, rgba: &[u8]) -> egui::ColorImage {
    let pixels = rgba
        .chunks_exact(4)
        .map(|p| {
            let a = p[3] as u32;
            let m = |c: u8| ((c as u32 * a + 127) / 255) as u8;
            Color32::from_rgba_premultiplied(m(p[0]), m(p[1]), m(p[2]), p[3])
        })
        .collect();
    egui::ColorImage { size: [w, h], pixels }
}
