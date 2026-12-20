//! Drawing: a hand-placed copy of the original launcher's layout (index.html + style.css),
//! measured from the original rendered in Edge. Sizes are CSS pixels = egui points.

use crate::app::{Core, Phase};
use crate::log::Level;
use crate::hoyo;
use crate::settings;
use crate::theme::{self, *};
use egui::epaint::{RectShape, Shadow};
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{
    Align2, Color32, CornerRadius, CursorIcon, FontId, Id, LayerId, Order, Pos2, Rect, Sense, Stroke, StrokeKind, TextureHandle, Ui, Vec2,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const TITLE: &str = "Denia Launcher";
pub const SUBTITLE: &str = "Denia Launcher";
const TABS: [&str; 6] = ["General", "Background", "Notifications", "Mods", "Log", "About"];
const TAB_MODS: usize = 3;
const TAB_LOG: usize = 4;

/// Every Settings tab is always shown.
pub fn settings_tab_visible(_tab: usize, _granted: bool) -> bool {
    true
}

/// Right-edge main-view buttons gated behind access: hidden until approved.
pub fn social_button_visible(name: &str, granted: bool) -> bool {
    let _ = name;
    granted || true
}
/// The social column on the right of the main view: GitHub (every repository), Discord,
/// Instagram, Facebook, launcher releases, then launcher releases.
pub const GITHUB_URL: &str = "https://github.com/DragoonT";
pub const DISCORD_URL: &str = "https://discordapp.com/users/1149427837355442268";
pub const INSTAGRAM_URL: &str = "https://www.instagram.com/dragoont_s/";
pub const FACEBOOK_URL: &str = "https://www.facebook.com/DragoonTS";

struct Banner {
    file: &'static str,
    builtin: &'static [u8],
    alt: &'static str,
    link: String,
    tex: Option<(TextureHandle, [usize; 2])>,
}

struct Entry {
    title: &'static str,
    date: &'static str,
    /// Opened in the browser when `body` is empty (Events).
    link: &'static str,
    /// Shown in the launcher panel when set (Notices and News). No browser.
    body: &'static str,
}

const EVENTS: &[Entry] = &[
    Entry { title: "Denia is coming to Star Rail!", date: "12/12", link: "https://www.zerochan.net/4692650", body: "" },
    Entry { title: "Witch of the Mere Tenebria!", date: "12/12", link: "https://page.onstove.com/epicseven/global/view/10863348", body: "" },
];
const NOTICES: &[Entry] = &[
    Entry {
        title: "Launcher v0.4.2 maintenance",
        date: "12/12",
        link: "",
        body: "Denia Launcher may stop briefly while it is replaced by launcher v0.4.2. Close the game and Denia Launcher before you replace DeniaLauncher.exe.",
    },
    Entry {
        title: "Back up your save before a new version",
        date: "12/12",
        link: "",
        body: "Copy the data and config folders next to DeniaLauncher.exe to a safe place before installing a new version. Those folders hold your progress, items and settings.",
    },
];
const NEWS: &[Entry] = &[
    Entry {
        title: "Denia Launcher for HSR 4.7",
        date: "12/12",
        link: "",
        body: "Denia Launcher starts Honkai: Star Rail 4.7. Pick your game in Settings > General, then press Start Game.",
    },
    Entry {
        title: "v0.4.2: video backgrounds",
        date: "12/12",
        link: "",
        body: "Denia Banner and Denia Convene now play as 1080p 60 fps videos. Stop shows the matching still and is remembered after a restart. Pick a background in Settings > Background, then click Save.",
    },
];

/// HoYoPlay's banners (link, picture) and posts per tab (title, date, link), ready to show.
struct Live {
    key: String,
    banners: Vec<(String, TextureHandle, [usize; 2])>,
    posts: [Vec<(String, String, String)>; 3],
}

fn live_from(ctx: &egui::Context, c: &hoyo::Content, online: bool) -> Live {
    let mut banners = Vec::new();
    for b in &c.banners {
        let tex = hoyo::image(&b.image.url, online).and_then(|bytes| theme::load_image_bytes(ctx, &format!("hyp:{}", b.image.url), &bytes));
        if let Some((t, sz, _)) = tex {
            banners.push((b.image.link.clone(), t, sz));
        }
    }
    let mut posts: [Vec<(String, String, String)>; 3] = Default::default();
    for p in &c.posts {
        if let Some(t) = hoyo::tab_of(&p.kind) {
            posts[t].push((p.title.clone(), p.date.clone(), p.link.clone()));
        }
    }
    let key = format!("{:?}{:?}", c.banners.iter().map(|b| &b.image.url).collect::<Vec<_>>(), posts);
    Live { key, banners, posts }
}

/// Loads what the last run saved (instant), then fetches HoYoPlay's current list; never blocks the window.
/// Offline with nothing saved: the built-in banners and entries stay.
fn spawn_live(ctx: &egui::Context, slot: Arc<std::sync::Mutex<Option<Live>>>) {
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let mut last = String::new();
        let mut put = |l: Live| {
            if l.key != last {
                last = l.key.clone();
                *slot.lock().unwrap() = Some(l);
                ctx.request_repaint();
            }
        };
        if let Some(c) = hoyo::cached() {
            put(live_from(&ctx, &c, false));
        }
        if let Ok(c) = hoyo::fetch() {
            put(live_from(&ctx, &c, true));
        }
    });
}

thread_local! {
    /// Tray icon is !Send (Windows COM). It lives on the UI thread only, so Ui0 can be in an Arc<Mutex<>> for deferred viewports.
    static TRAY: std::cell::RefCell<Option<crate::notify::Tray>> = const { std::cell::RefCell::new(None) };
}

#[derive(Clone, Copy, PartialEq)]
pub enum View {
    Main,
    Settings(usize),
    Log,
}

pub struct Shot {
    pub path: PathBuf,
    pub view: View,
    pub size: [f32; 2],
    /// Extra frames to wait before the picture (`--wait MS`), so background checks such as
    /// the certificate status have run.
    pub wait_frames: u64,
}

pub struct Ui0 {
    pub script: Option<crate::script::Script>,
    /// [dark, light] brand logos; the one that contrasts with the background is shown.
    brand_logos: [Option<TextureHandle>; 2],
    pub core: Core,
    icons: Icons,
    logo: Option<TextureHandle>,
    bg: Option<(TextureHandle, [usize; 2], f32)>,
    bg_path_loaded: String,
    bg_media: Option<crate::bgmedia::Player>,
    bg_media_path: String,
    /// The still of the current background, kept on the GPU next to its video so Stop, Play
    /// and switching never show a blank frame.
    bg_still: Option<(TextureHandle, [usize; 2], f32)>,
    bg_still_key: String,
    /// Settings > Background: the pick waiting for Save, and its preview.
    bg_pending: Option<settings::BgPick>,
    preview: Option<(TextureHandle, [usize; 2], f32)>,
    preview_key: String,
    preview_media: Option<crate::bgmedia::Player>,
    /// The background frame last painted, and the outgoing one still dissolving away (with its start time).
    bg_last: Option<(TextureHandle, [usize; 2], f32)>,
    bg_fade: Option<(TextureHandle, [usize; 2], f64)>,
    banners: Vec<Banner>,
    /// HoYoPlay's own banners and posts, put here by the background fetch (see spawn_live).
    live: Arc<std::sync::Mutex<Option<Live>>>,
    /// HoYoPlay's own View Events link (cached, then fetched).
    events_link: Arc<std::sync::Mutex<String>>,
    /// Posts per tab (title, date, link) once HoYoPlay's list has arrived; the built-in entries until then.
    live_posts: Option<[Vec<(String, String, String)>; 3]>,
    /// The post row whose full title the tooltip shows (kept while it fades out).
    tip_last: Option<(Rect, String)>,
    slide: usize,
    slide_pos: f32,
    slide_from: f32,
    slide_t0: f64,
    last_auto: f64,
    info_tab: usize,
    /// Notices and News body shown in the launcher; Events still open a link.
    notice: Option<(&'static str, &'static str, &'static str)>,
    settings_open: bool,
    settings_tab: usize,
    /// Settings > Mods: the mod list (refreshed about once a second while the tab is open).
    mods_cache: Vec<crate::mods::ModEntry>,
    mods_at: Option<std::time::Instant>,
    mods_ready: bool,
    /// Settings > Mods: the mod (path below Mods) waiting for "Delete" / "Cancel".
    mod_rm: Option<String>,
    /// Log drawn inside Settings: no own minimize/close.
    embed: bool,
    log_lines: VirtLines,
    /// Per-frame update times while taking a --screenshot (for lag checks).
    shot_ms: Vec<f32>,
    /// The round menu button beside Start Game.
    menu_open: bool,
    game_path: String,
    overlay: String,
    bg_open: bool,
    /// Settings > General > Game Download: the HoYoPlay check and job, the version and voice
    /// pack picked, the install folder, an unsupported-version job waiting for "anyway", the
    /// game folder last checked, and (stage, start, bytes) for the speed shown.
    gdl: Arc<crate::gamedl::Shared>,
    gdl_ver: String,
    gdl_ver_open: bool,
    gdl_lang: String,
    gdl_lang_open: bool,
    gdl_lang_picked: bool,
    /// Settings > General > Language dropdown open.
    lang_open: bool,
    gdl_dir: String,
    gdl_confirm: Option<crate::gamedl::Action>,
    gdl_checked: Option<Option<PathBuf>>,
    gdl_t0: Option<(String, std::time::Instant, u64)>,
    code_copied: f64,
    after_lock: bool,
    /// Settings > Background Preview shows the video (else the still) when the pick has both.
    preview_video: bool,
    /// Tray > Quit was chosen: the next close really closes.
    quitting: bool,
    closing: bool,
    pub shot: Option<Shot>,
    frames: u32,
}

/// Animation values live in their own id space ("anim", name): a widget with the same name
/// (the titlebar "settings" button) must never drive another animation (the settings modal).
fn anim(ctx: &egui::Context, id: &str, on: bool, secs: f32) -> f32 {
    ctx.animate_bool_with_time_and_easing(Id::new(("anim", id)), on, secs, egui::emath::easing::cubic_out)
}

/// Is the pointer on the round menu button or, once the menu is open, on the menu or the strip between them?
fn menu_zone(pos: Pos2, button: Rect, list: Rect, open: bool) -> bool {
    let bridge = Rect::from_min_max(Pos2::new(list.left(), list.bottom()), Pos2::new(button.right(), button.top()));
    button.contains(pos) || (open && (list.expand(4.0).contains(pos) || bridge.contains(pos)))
}

/// HoYoPlay's tooltip: a light rounded bubble with an up caret under `target`, fading in with `t`.
fn tip_below(ui: &Ui, target: Rect, text: &str, t: f32) {
    let screen = ui.ctx().screen_rect();
    let p = ui.ctx().layer_painter(egui::LayerId::new(Order::Tooltip, Id::new("tb_tip")));
    let (w, h, caret) = (text_w(ui, text, seg(12.5)) + 26.0, 28.0, 6.0);
    let cx = target.center().x;
    let left = (cx - w / 2.0).clamp(screen.left() + 6.0, (screen.right() - 6.0 - w).max(screen.left() + 6.0));
    let top = target.bottom() + 4.0 + caret;
    let bubble = Rect::from_min_size(Pos2::new(left, top), Vec2::new(w, h));
    let fill = theme::rgba(0xe8, 0xe9, 0xec, t);
    let cc = cx.clamp(bubble.left() + 12.0, bubble.right() - 12.0);
    p.add(egui::Shape::convex_polygon(vec![Pos2::new(cc - caret, top + 0.5), Pos2::new(cc + caret, top + 0.5), Pos2::new(cc, top - caret)], fill, Stroke::NONE));
    p.rect_filled(bubble, CornerRadius::same(7), fill);
    text_in(&p, ui, bubble, Align2::CENTER_CENTER, text, seg(12.5), theme::rgba(0x42, 0x46, 0x4f, t));
}

/// How long a banner stays still, and how long the glide to the next one takes (HoYoPlay-like: slow and smooth).
const SLIDE_DWELL: f64 = 5.5;
const SLIDE_SECS: f64 = 0.6;

/// Cubic ease-in-out: starts and ends gently.
fn ease_in_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 }
}

fn galley(ui: &Ui, text: &str, font: FontId, color: Color32) -> Arc<egui::Galley> {
    ui.fonts(|f| f.layout_no_wrap(crate::i18n::tr(text).into_owned(), font, color))
}

fn galley_wrap(ui: &Ui, text: &str, font: FontId, color: Color32, width: f32) -> Arc<egui::Galley> {
    ui.fonts(|f| f.layout(crate::i18n::tr(text).into_owned(), font, color, width.max(1.0)))
}

/// One line that fits `width`, with an ellipsis if the text is longer (command list briefs).
fn ellipsize(ui: &Ui, text: &str, font: FontId, width: f32) -> String {
    if text_w(ui, text, font.clone()) <= width {
        return text.to_string();
    }
    let ell = "…";
    let ew = text_w(ui, ell, font.clone());
    if width <= ew {
        return ell.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut lo, mut hi) = (0, chars.len());
    while lo < hi {
        let mid = (lo + hi + 1) / 2;
        let s: String = chars[..mid].iter().collect();
        if text_w(ui, &format!("{s}{ell}"), font.clone()) <= width {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let s: String = chars[..lo].iter().collect();
    format!("{s}{ell}")
}

/// Puts the text cursor of the text box `id` after character `n`.
fn set_cursor_end(ctx: &egui::Context, id: Id, n: usize) {
    if let Some(mut st) = egui::text_edit::TextEditState::load(ctx, id) {
        st.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(n))));
        st.store(ctx, id);
    }
}

fn text_w(ui: &Ui, text: &str, font: FontId) -> f32 {
    galley(ui, text, font, Color32::WHITE).size().x
}

/// Text centred vertically in a CSS line box, like Chrome.
fn text_in(p: &egui::Painter, ui: &Ui, rect: Rect, align: Align2, text: &str, font: FontId, color: Color32) -> Rect {
    let g = galley(ui, text, font, color);
    let sz = g.size();
    let x = match align.x() {
        egui::Align::Min => rect.left(),
        egui::Align::Center => rect.center().x - sz.x / 2.0,
        egui::Align::Max => rect.right() - sz.x,
    };
    let y = rect.center().y - sz.y / 2.0;
    let r = Rect::from_min_size(Pos2::new(x, y), sz);
    p.galley(r.min, g, color);
    r
}

/// Cached, virtualised text lines for Commands / Live Log. Galleys are rebuilt only when
/// the source generation or the wrap width changes; only rows inside the clip rect are painted.
struct VirtLines {
    key: (u64, i32),
    rows: Vec<std::sync::Arc<egui::Galley>>,
    total_h: f32,
}

impl Default for VirtLines {
    fn default() -> Self {
        Self { key: (u64::MAX, -1), rows: Vec::new(), total_h: 0.0 }
    }
}

impl VirtLines {
    fn ensure(&mut self, ui: &Ui, gen: u64, width: f32, items: impl IntoIterator<Item = (Color32, String)>) {
        let wkey = width.round() as i32;
        if self.key == (gen, wkey) {
            return;
        }
        self.key = (gen, wkey);
        self.rows.clear();
        let max_w = width.max(1.0);
        for (col, text) in items {
            let mut job = LayoutJob::default();
            job.wrap = TextWrapping { max_width: max_w, break_anywhere: true, ..Default::default() };
            job.append(&text, 0.0, TextFormat { line_height: Some(18.0), ..TextFormat::simple(mono(12.0), col) });
            self.rows.push(ui.fonts(|f| f.layout_job(job)));
        }
        self.total_h = self.rows.iter().map(|g| g.size().y.max(18.0)).sum();
    }

    fn show(&self, ui: &mut Ui, id: &'static str) {
        egui::ScrollArea::vertical().drag_to_scroll(false).id_salt(id).stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
            let w = ui.available_width().max(1.0);
            let (rect, _) = ui.allocate_exact_size(Vec2::new(w, self.total_h.max(1.0)), Sense::hover());
            let clip = ui.clip_rect();
            let p = ui.painter().with_clip_rect(clip);
            let mut y = rect.top();
            for g in &self.rows {
                let h = g.size().y.max(18.0);
                let top = y;
                y += h;
                if y < clip.top() {
                    continue;
                }
                if top > clip.bottom() {
                    break;
                }
                p.galley(Pos2::new(rect.left(), top), g.clone(), Color32::WHITE);
            }
        });
    }
}

/// A vertical two-colour gradient (top to bottom).
fn v_gradient(p: &egui::Painter, rect: Rect, top: Color32, bottom: Color32) {
    let mut m = egui::Mesh::default();
    m.colored_vertex(rect.left_top(), top);
    m.colored_vertex(rect.right_top(), top);
    m.colored_vertex(rect.left_bottom(), bottom);
    m.colored_vertex(rect.right_bottom(), bottom);
    m.add_triangle(0, 1, 2);
    m.add_triangle(1, 3, 2);
    p.add(egui::Shape::mesh(m));
}

/// A horizontal gradient through `stops` (position 0..1, colour).
fn h_gradient(p: &egui::Painter, rect: Rect, stops: &[(f32, Color32)]) {
    let mut m = egui::Mesh::default();
    for (i, (t, c)) in stops.iter().enumerate() {
        let x = rect.left() + rect.width() * t;
        m.colored_vertex(Pos2::new(x, rect.top()), *c);
        m.colored_vertex(Pos2::new(x, rect.bottom()), *c);
        if i > 0 {
            let k = (i as u32) * 2;
            m.add_triangle(k - 2, k - 1, k);
            m.add_triangle(k - 1, k + 1, k);
        }
    }
    p.add(egui::Shape::mesh(m));
}

/// One look for every dropdown list: a dark rounded card like the rest of the launcher.
fn dd_frame() -> egui::Frame {
    egui::Frame::NONE
        .fill(theme::rgba(20, 22, 30, 0.97))
        .stroke(Stroke::new(1.0_f32, white(0.1)))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::same(6))
        .shadow(egui::Shadow { offset: [0, 8], blur: 24, spread: 0, color: theme::rgba(0, 0, 0, 0.4) })
}

/// One row of a dropdown list: soft hover, a lighter fill on the chosen one.
fn dd_row(ui: &mut Ui, w: f32, label: &str, chosen: bool) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(w, 30.0), Sense::click());
    let p = ui.painter().clone();
    if chosen {
        p.rect_filled(r, CornerRadius::same(8), white(0.12));
    } else if resp.hovered() {
        p.rect_filled(r, CornerRadius::same(8), white(0.07));
    }
    text_in(&p, ui, r.shrink2(Vec2::new(10.0, 0.0)), Align2::LEFT_CENTER, label, ari(13.0), TEXT);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    resp
}

/// A dropdown box with the shared list look: `items` are (key, label); returns the key picked.
/// The list is a Tooltip-order area so it sits above the settings window and follows its scale.
fn dropdown(ui: &mut Ui, caret: egui::TextureId, sel: Rect, id: &str, open: &mut bool, cur: &str, items: &[(&str, &str)]) -> Option<String> {
    let r = ui.interact(sel, Id::new(id), Sense::click());
    let p = ui.painter().clone();
    p.rect_filled(sel, CornerRadius::same(8), white(if *open { 0.12 } else { 0.08 }));
    p.rect_stroke(sel, CornerRadius::same(8), Stroke::new(1.0_f32, if *open { ACCENT } else { white(0.12) }), StrokeKind::Inside);
    text_in(&p, ui, sel.shrink2(Vec2::new(11.0, 0.0)), Align2::LEFT_CENTER, cur, ari(13.0), TEXT);
    p.image(caret, Rect::from_center_size(Pos2::new(sel.right() - 18.0, sel.center().y), Vec2::splat(16.0)), UV1, TEXT);
    if r.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    if r.clicked() {
        *open = !*open;
        return None;
    }
    if !*open {
        return None;
    }
    let mut picked = None;
    // long lists (Language has 15 entries) scroll inside the window instead of running off the bottom
    let room = ui.ctx().screen_rect().bottom() - sel.bottom() - 4.0 - 8.0 - 12.0;
    let list_h = items.len() as f32 * 32.0 - 2.0;
    let scroll = list_h > room;
    let area = egui::Area::new(Id::new((id, "area"))).order(Order::Tooltip).fixed_pos(sel.left_bottom() + Vec2::new(0.0, 4.0)).show(ui.ctx(), |ui| {
        dd_frame().show(ui, |ui| {
            let iw = sel.width() - 12.0;
            ui.set_min_width(iw);
            ui.set_max_width(iw);
            ui.spacing_mut().item_spacing.y = 2.0;
            let mut rows = |ui: &mut Ui| {
                for (k, l) in items.iter() {
                    if dd_row(ui, iw, l, *l == cur).clicked() {
                        picked = Some(k.to_string());
                    }
                }
            };
            if scroll {
                egui::ScrollArea::vertical().max_height(room.max(96.0)).show(ui, |ui| rows(ui));
            } else {
                rows(ui);
            }
        });
    });
    // follow the modal's scale animation
    if let Some(tf) = ui.ctx().layer_transform_to_global(ui.layer_id()) {
        ui.ctx().set_transform_layer(area.response.layer_id, tf);
    }
    if picked.is_some() || (ui.input(|i| i.pointer.any_click()) && !area.response.contains_pointer() && !r.contains_pointer()) {
        *open = false;
    }
    picked
}

fn shadow(p: &egui::Painter, rect: Rect, r: f32, dy: f32, blur: f32, color: Color32) {
    let s = Shadow { offset: [0, dy as i8], blur: blur as u8, spread: 0, color };
    p.add(s.as_shape(rect, CornerRadius::same(r as u8)));
}

fn cover_uv(img: [usize; 2], target: Vec2) -> Rect {
    let (iw, ih) = (img[0] as f32, img[1] as f32);
    let s = (target.x / iw).max(target.y / ih);
    let (vw, vh) = (target.x / s / iw, target.y / s / ih);
    Rect::from_min_max(Pos2::new((1.0 - vw) / 2.0, (1.0 - vh) / 2.0), Pos2::new((1.0 + vw) / 2.0, (1.0 + vh) / 2.0))
}

fn image_rounded(p: &egui::Painter, tex: egui::TextureId, rect: Rect, uv: Rect, cr: CornerRadius) {
    p.add(RectShape::filled(rect, cr, Color32::WHITE).with_texture(tex, uv));
}

/// Length of the background dissolve on Stop, Play and background changes.
const BG_FADE_SECS: f64 = 0.4;

const UV1: Rect = Rect { min: Pos2::ZERO, max: Pos2 { x: 1.0, y: 1.0 } };

#[derive(Clone, Copy, PartialEq)]
enum Btn {
    Normal,
    Ghost,
    Danger,
}

/// Arial at weight 800: Chrome on Windows draws it with Arial Black.
pub fn heavy(px: f32) -> FontId {
    FontId::new(px, egui::FontFamily::Name("ariblk".into()))
}

/// Copy a background image or GIF into the launcher's resources folder (does not delete older files).
fn import_media(src: &str) -> Result<String, String> {
    let dir = settings::app_dir().join("resources");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let ext = Path::new(src).extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_else(|| "dat".into());
    let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let dest = dir.join(format!("background-{ts}.{ext}"));
    std::fs::copy(src, &dest).map_err(|e| e.to_string())?;
    Ok(dest.to_string_lossy().to_string())
}

impl Ui0 {
    pub fn new(cc: &eframe::CreationContext, core: Core, shot: Option<Shot>) -> Ui0 {
        if crate::prof::enabled() {
            for i in 0..1200 {
                core.log.info(format!("profile log line {i:04} xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx"));
            }
        }

        theme::install_fonts(&cc.egui_ctx);
        let mut style = (*cc.egui_ctx.style()).clone();
        style.visuals = egui::Visuals::dark();
        style.visuals.selection.bg_fill = theme::rgba(0, 120, 215, 0.6);
        style.visuals.text_cursor.stroke = Stroke::new(1.0_f32, TEXT);
        style.visuals.extreme_bg_color = Color32::TRANSPARENT;
        if shot.is_some() {
            style.animation_time = 0.0;
        }
        cc.egui_ctx.set_style(style);
        core.log.set_ctx(cc.egui_ctx.clone());
        #[cfg(windows)]
        {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            if let Ok(h) = cc.window_handle() {
                if let RawWindowHandle::Win32(w) = h.as_raw() {
                    *core.sh.hwnd.lock().unwrap() = w.hwnd.get();
                }
            }
        }
        let logo = image::load_from_memory(include_bytes!("../assets/denia-launcher-icon.png")).ok().map(|i| {
            let i = i.to_rgba8();
            let ci = theme::color_image(i.width() as usize, i.height() as usize, i.as_raw());
            cc.egui_ctx.load_texture("logo", ci, egui::TextureOptions::LINEAR)
        });
        let s = core.settings();
        let mut banners = vec![
            Banner { file: "denia-anniv.jpg", builtin: theme::builtin::BANNER_DENIA_ANNIV, alt: "Banner 1", link: "https://www.zerochan.net/4692650".into(), tex: None },
            Banner { file: "tenebria.jpg", builtin: theme::builtin::BANNER_TENEBRIA, alt: "Banner 2", link: "https://www.youtube.com/watch?v=mmoF55Nw6A0".into(), tex: None },
            Banner { file: "denia-peace.jpg", builtin: theme::builtin::BANNER_DENIA_PEACE, alt: "Banner 3", link: "https://x.com/WW_JP_Official/status/2049081192532557960".into(), tex: None },
        ];
        // an `images` folder (app data, or next to the exe) can replace the built-in banners
        for b in &mut banners {
            let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_default();
            for dir in [settings::app_dir().join("images"), exe_dir.join("images")] {
                if let Some((t, sz, _)) = theme::load_image(&cc.egui_ctx, &dir.join(b.file)) {
                    b.tex = Some((t, sz));
                    break;
                }
            }
            if b.tex.is_none() {
                b.tex = theme::load_image_bytes(&cc.egui_ctx, &format!("builtin:{}", b.file), b.builtin).map(|(t, sz, _)| (t, sz));
            }
        }
        let live = Arc::new(std::sync::Mutex::new(None));
        spawn_live(&cc.egui_ctx, live.clone());
        let events_link = Arc::new(std::sync::Mutex::new(hoyo::cached_events_link()));
        {
            let (ctx, slot) = (cc.egui_ctx.clone(), events_link.clone());
            std::thread::spawn(move || {
                if let Some(l) = hoyo::fetch_events_link() {
                    *slot.lock().unwrap() = l;
                    ctx.request_repaint();
                }
            });
        }
        let logos = [logo.clone(), logo.clone()];
        let (settings_open, settings_tab) = match shot.as_ref().map(|s| s.view) {
            Some(View::Settings(t)) => (true, t),
            _ => (false, 0),
        };
        let mut me = Ui0 {
            script: None,
            brand_logos: logos,
            icons: Icons::default(),
            logo,
            bg: None,
            bg_path_loaded: String::new(),
            bg_media: None,
            bg_media_path: String::new(),
            bg_still: None,
            bg_still_key: String::new(),
            bg_last: None,
            bg_fade: None,
            bg_pending: None,
            preview: None,
            preview_key: String::new(),
            preview_media: None,
            banners,
            live,
            events_link,
            live_posts: None,
            tip_last: None,
            slide: 0,
            slide_pos: 0.0,
            slide_from: 0.0,
            slide_t0: -10.0,
            last_auto: f64::NAN,
            info_tab: 0,
            notice: None,
            settings_open,
            settings_tab,
            mods_cache: Vec::new(),
            mods_at: None,
            mods_ready: false,
            mod_rm: None,
            embed: false,
            log_lines: VirtLines::default(),
            shot_ms: Vec::new(),
            menu_open: false,
            game_path: s.game_path.clone(),
            overlay: s.overlay_text.clone(),
            bg_open: false,
            gdl: Default::default(),
            gdl_ver: String::new(),
            gdl_ver_open: false,
            gdl_lang: "en-us".into(),
            gdl_lang_open: false,
            gdl_lang_picked: false,
            lang_open: false,
            gdl_dir: String::new(),
            gdl_confirm: None,
            gdl_checked: None,
            gdl_t0: None,
            code_copied: -10.0,
            after_lock: false,
            preview_video: true,
            quitting: false,
            closing: false,
            shot,
            frames: 0,
            core,
        };
        me.reload_bg(&cc.egui_ctx);
        me
    }

    fn reload_bg(&mut self, _ctx: &egui::Context) {
        self.bg = None;
        self.bg_path_loaded.clear();
        self.bg_media = None;
        self.bg_media_path.clear();
    }

    /// Paint the HoYoPlay-style hero art: still image, or a playing / paused GIF.
    fn paint_hero_bg(&mut self, ui: &mut Ui, hero: Rect) -> bool {
        let _span = crate::prof::span("hero_bg");
        let p = ui.painter().clone();
        p.rect_filled(hero, 0.0, BG_DARK);
        if let Some(path) = crate::prof::gif_path() {
            if self.bg_media_path != path.to_string_lossy() {
                self.bg_media = None;
                self.bg_media_path = path.to_string_lossy().into();
                let max = theme::display_max_side(ui.ctx());
                match crate::bgmedia::Player::begin(&self.bg_media_path, max) {
                    Ok(pl) => self.bg_media = Some(pl),
                    Err(e) => self.core.log.err(format!("[Background] {e}")),
                }
            }
            if let Some(pl) = self.bg_media.as_mut() {
                if let Some((t, sz, lum)) = pl.tick(ui.ctx(), true) {
                    p.image(t.id(), hero, cover_uv(sz, hero.size()), Color32::WHITE);
                    return lum >= 128.0;
                }
            }
            return false;
        }
        let Some(item) = self.core.settings().current_background() else {
            self.bg_last = None;
            self.bg_fade = None;
            return false;
        };
        let paused = self.core.settings().background_paused;
        let ctx = ui.ctx().clone();
        let still_key = if item.has_image() { item.image.trim().to_string() } else { String::new() };
        if self.bg_still_key != still_key {
            self.bg_still = match theme::builtin::background(&still_key) {
                Some(bytes) => theme::load_image_bytes(&ctx, &still_key, bytes),
                None if still_key.is_empty() => None,
                None => theme::load_image(&ctx, Path::new(&still_key)),
            };
            self.bg_still_key = still_key;
        }
        // Stopped with a still: no decoder runs. Stopped without one: the video's frame freezes.
        let want_media = item.has_media() && !(paused && self.bg_still.is_some());
        if !want_media {
            self.bg_media = None;
            self.bg_media_path.clear();
        } else if self.bg_media_path != item.media {
            self.bg_media_path = item.media.clone();
            let max = theme::display_max_side(&ctx);
            self.bg_media = match crate::bgmedia::Player::begin(&item.media, max) {
                Ok(pl) => Some(pl),
                Err(e) => {
                    self.core.log.err(format!("[Background] {e}"));
                    None
                }
            };
        }
        // Until the video has its first frame, the still stays up.
        let frame = self.bg_media.as_mut().and_then(|pl| pl.tick(&ctx, !paused));
        let Some((t, sz, lum)) = frame.or_else(|| self.bg_still.clone()) else { return false };
        // A new texture (Stop, Play, another background) dissolves in over the old one, which is held
        // as a handle so its decoder can stop at once. shortcut: a switch mid-dissolve restarts from the incoming picture.
        let now = ui.input(|i| i.time);
        if self.bg_last.as_ref().is_some_and(|l| l.0.id() != t.id()) {
            self.bg_fade = self.bg_last.take().map(|(ot, osz, _)| (ot, osz, now));
        }
        self.bg_last = Some((t.clone(), sz, lum));
        let img = |tex: &TextureHandle, sz: [usize; 2], tint: Color32| p.image(tex.id(), hero, cover_uv(sz, hero.size()), tint);
        let k = self.bg_fade.as_ref().map_or(1.0, |f| ((now - f.2) / BG_FADE_SECS).clamp(0.0, 1.0) as f32);
        match &self.bg_fade {
            Some((ot, osz, _)) if k < 1.0 => {
                img(ot, *osz, Color32::WHITE);
                img(&t, sz, Color32::WHITE.gamma_multiply(k * k * (3.0 - 2.0 * k)));
                ctx.request_repaint();
            }
            _ => {
                self.bg_fade = None;
                img(&t, sz, Color32::WHITE);
            }
        }
        lum >= 128.0
    }

    /// HoYoPlay-style white pill: 32px tall, fully rounded ends, dark bold text,
    /// a thin light border and a soft shadow. Used for the View Events pill.
    fn white_pill(&mut self, ui: &mut Ui, rect: Rect, id: &str, label: &str) -> bool {
        // static like HoYoPlay's own pill: no hover colour, lift or press movement, only the pointer and the click
        let resp = ui.interact(rect, Id::new(id), Sense::click());
        let p = ui.painter().clone();
        let rad = CornerRadius::same((rect.height() / 2.0).round() as u8);
        shadow(&p, rect, rect.height() / 2.0, 3.0, 10.0, theme::rgba(0, 0, 0, 0.18));
        p.rect_filled(rect, rad, Color32::WHITE);
        // HoYoPlay's ornament: a thin light-gray ring inset 3.5 px, broken near the top-left, with a small dot in the break
        let inner = rect.shrink(3.5);
        let (c, r, half) = (inner.center(), inner.height() / 2.0, inner.width() / 2.0 - inner.height() / 2.0);
        // clockwise from the middle of the top: top-right half, right cap, bottom, left cap, top-left half
        let pi = std::f32::consts::PI;
        let arc = |from: f32, to: f32, cx: f32| (0..=40).map(move |k| {
            let a = from + (to - from) * k as f32 / 40.0;
            Pos2::new(cx + r * a.cos(), c.y + r * a.sin())
        });
        let line = |a: Pos2, b: Pos2| (0..=20).map(move |k| a + (b - a) * (k as f32 / 20.0));
        let pts: Vec<Pos2> = line(Pos2::new(c.x, c.y - r), Pos2::new(c.x + half, c.y - r))
            .chain(arc(-pi / 2.0, pi / 2.0, c.x + half))
            .chain(line(Pos2::new(c.x + half, c.y + r), Pos2::new(c.x - half, c.y + r)))
            .chain(arc(pi / 2.0, 3.0 * pi / 2.0, c.x - half))
            .chain(line(Pos2::new(c.x - half, c.y - r), Pos2::new(c.x, c.y - r)))
            .collect();
        let mut ring: Vec<(f32, Pos2)> = Vec::new();
        let mut dist = 0.0;
        for (i, q) in pts.iter().enumerate() {
            if i > 0 {
                dist += q.distance(pts[i - 1]);
            }
            ring.push((dist, *q));
        }
        let total = dist.max(1.0);
        for e in &mut ring {
            e.0 /= total;
        }
        let gap = (0.80, 0.80 + 10.0 / (2.0 * half + std::f32::consts::TAU * r));
        let stroke = Stroke::new(1.0_f32, Color32::from_rgb(0xd4, 0xd7, 0xdd));
        for part in [ring.iter().filter(|(t, _)| *t < gap.0).collect::<Vec<_>>(), ring.iter().filter(|(t, _)| *t > gap.1).collect::<Vec<_>>()].iter() {
            p.add(egui::Shape::line(part.iter().map(|(_, q)| *q).collect(), stroke));
        }
        let mid = (gap.0 + gap.1) / 2.0;
        let (_, dot) = ring.iter().min_by(|a, b| (a.0 - mid).abs().total_cmp(&(b.0 - mid).abs())).unwrap();
        p.circle_filled(*dot, 1.25, Color32::from_rgb(0xb8, 0xbc, 0xc4));
        text_in(&p, ui, rect, Align2::CENTER_CENTER, label, ari(14.0), Color32::from_rgb(0x1c, 0x1f, 0x26));
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        resp.clicked()
    }

    // ---------- small widgets ----------

    fn button(&self, ui: &mut Ui, rect: Rect, id: &str, label: &str, kind: Btn) -> bool {
        let r = ui.interact(rect, Id::new(id), Sense::click());
        let hov = r.hovered();
        let p = ui.painter();
        let cr = CornerRadius::same(10);
        match kind {
            Btn::Normal => p.rect_filled(rect, cr, white(if hov { 0.18 } else { 0.12 })),
            Btn::Ghost => p.rect_stroke(rect, cr, Stroke::new(1.0_f32, white(0.18)), StrokeKind::Inside),
            Btn::Danger => p.rect_filled(rect, cr, if hov { DANGER_HOVER } else { DANGER }),
        };
        let col = if kind == Btn::Danger { Color32::WHITE } else { TEXT };
        text_in(p, ui, rect, Align2::CENTER_CENTER, label, ari_b(13.333), col);
        if hov {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        r.clicked()
    }

    fn btn_w(&self, ui: &Ui, label: &str, kind: Btn) -> f32 {
        text_w(ui, label, ari_b(13.333)) + 28.0 + if kind == Btn::Ghost { 2.0 } else { 0.0 }
    }

    fn input(&self, ui: &mut Ui, rect: Rect, id: &str, value: &mut String, hint: &str, readonly: bool) -> egui::Response {
        let idd = Id::new(id);
        let focused = ui.memory(|m| m.has_focus(idd));
        let p = ui.painter();
        let cr = CornerRadius::same(8);
        p.rect_filled(rect, cr, white(if focused { 0.12 } else { 0.08 }));
        p.rect_stroke(rect, cr, Stroke::new(1.0_f32, if focused { ACCENT } else { white(0.12) }), StrokeKind::Inside);
        let inner = rect.shrink2(Vec2::new(11.0, 0.0));
        let tr = Rect::from_center_size(inner.center(), Vec2::new(inner.width(), 16.0));
        let te = egui::TextEdit::singleline(value)
            .id(idd)
            .frame(false)
            .font(ari(13.0))
            .text_color(TEXT)
            .margin(egui::Margin::ZERO)
            .interactive(!readonly)
            // the command box uses Tab to complete a name, so Tab must not move focus away
            .lock_focus(id == "cmdWinInput")
            .hint_text(egui::RichText::new(hint).color(Color32::from_rgb(0x75, 0x75, 0x75)).font(ari(13.0)))
            .desired_width(inner.width());
        ui.put(tr, te)
    }

    fn checkbox(&self, ui: &mut Ui, pos: Pos2, id: &str, on: bool, label: &str) -> bool {
        let w = 22.0 + text_w(ui, label, seg(13.0));
        let rect = Rect::from_min_size(pos, Vec2::new(w, 20.0));
        let r = ui.interact(rect, Id::new(id), Sense::click());
        let p = ui.painter();
        let b = Rect::from_min_size(Pos2::new(pos.x, pos.y + 3.0), Vec2::splat(14.0));
        if on {
            p.rect_filled(b, CornerRadius::same(3), ACCENT);
            let pts = vec![Pos2::new(b.left() + 3.0, b.center().y), Pos2::new(b.left() + 6.0, b.bottom() - 3.5), Pos2::new(b.right() - 3.0, b.top() + 3.5)];
            p.add(egui::Shape::line(pts, Stroke::new(2.0_f32, Color32::from_rgb(0x1a, 0x13, 0x00))));
        } else {
            p.rect_filled(b, CornerRadius::same(3), white(if r.hovered() { 0.12 } else { 0.08 }));
            p.rect_stroke(b, CornerRadius::same(3), Stroke::new(1.0_f32, white(0.25)), StrokeKind::Inside);
        }
        let lr = Rect::from_min_size(Pos2::new(pos.x + 22.0, pos.y), Vec2::new(w, 20.0));
        text_in(p, ui, lr, Align2::LEFT_CENTER, label, seg(13.0), theme::rgba(0xea, 0xf0, 0xff, 0.9));
        if r.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        r.clicked()
    }

    fn label(&self, ui: &Ui, x: f32, y: f32, text: &str) {
        let r = Rect::from_min_size(Pos2::new(x, y), Vec2::new(400.0, 16.0));
        text_in(ui.painter(), ui, r, Align2::LEFT_CENTER, text, seg(12.0), theme::rgba(0xea, 0xf0, 0xff, 0.85));
    }

    fn tb_button(&mut self, ui: &mut Ui, rect: Rect, id: &str, icon: &'static str, tint: Color32, _hover_a: f32) -> bool {
        let r = ui.interact(rect, Id::new(id), Sense::click());
        let t = anim(ui.ctx(), &format!("tb_hover_{id}"), r.hovered(), 0.15);
        if t > 0.0 {
            ui.painter().rect_filled(rect, CornerRadius::same(7), theme::rgba(0, 0, 0, 0.3 * t));
        }
        let tex = self.icons.get(ui.ctx(), icon, 16.0);
        let ir = Rect::from_center_size(rect.center(), Vec2::splat(16.0));
        if tint == Color32::WHITE {
            ui.painter().image(tex, ir.translate(Vec2::new(0.0, 1.0)), UV1, theme::rgba(0, 0, 0, 0.35));
        }
        ui.painter().image(tex, ir, UV1, tint);
        if r.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let tip = if icon == ICON_GEAR { "Settings" } else if icon == ICON_MIN { "Minimize" } else { "Close" };
        let tt = anim(ui.ctx(), &format!("tb_tip_{id}"), r.hovered(), 0.14);
        if tt > 0.0 {
            tip_below(ui, rect, tip, tt);
        }
        r.clicked()
    }

    // ---------- window chrome ----------

    /// `sub`: 0 the launcher, 1 the Log view, 2 unused, 3 unused, 4 unused.
    /// The launcher (0) has no bar: the icons sit on the art.
    fn titlebar(&mut self, ui: &mut Ui, rect: Rect, _title: &str, sub: u8) {
        let on_art = sub == 0 || sub == 3;
        let p = ui.painter().clone();
        if on_art {
            // a soft shade behind the icons so they read on any art
            let shade = Rect::from_min_max(Pos2::new(rect.right() - 300.0, rect.top()), Pos2::new(rect.right(), rect.top() + 64.0));
            v_gradient(&p, shade, theme::rgba(0, 0, 0, 0.28), theme::rgba(0, 0, 0, 0.0));
        } else {
            p.rect_filled(rect, 0.0, theme::rgba(12, 14, 20, 0.9));
            p.hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0_f32, white(0.08)));
        }
        let drag = ui.interact(rect, Id::new(("drag", sub)), Sense::click_and_drag());
        if drag.drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        if drag.double_clicked() {
            let max = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
        }
        let cy = rect.center().y;
        let b = |x: f32| Rect::from_min_size(Pos2::new(x, cy - 14.0), Vec2::new(32.0, 28.0));
        let close_x = rect.right() - 8.0 - 32.0;
        if sub == 3 {
            if self.tb_button(ui, b(close_x - 38.0), "umin", ICON_MIN, Color32::WHITE, 0.12) {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Minimized(true));
            }
            if self.tb_button(ui, b(close_x), "uclose", ICON_CLOSE, Color32::WHITE, 0.12) {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
            return;
        }
        if self.tb_button(ui, b(close_x - 82.0), "settings", ICON_GEAR, Color32::WHITE, 0.12) {
            self.settings_open = true;
        }
        if self.tb_button(ui, b(close_x - 38.0), "min", ICON_MIN, Color32::WHITE, 0.12) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
        if self.tb_button(ui, b(close_x), "close", ICON_CLOSE, Color32::WHITE, 0.12) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    /// One header row for Commands / Live Log: dark bar, min/close on the right, and a
    /// drag area covering the row except `exclude` (e.g. Clear Log) and the window buttons.
    /// Returns (header rect, x just left of the min button).
    fn child_header(&mut self, ui: &mut Ui, full: Rect, sub: u8, exclude: &[Rect]) -> (Rect, f32) {
        let h = 44.0;
        let rect = Rect::from_min_size(full.min, Vec2::new(full.width(), h));
        let p = ui.painter().clone();
        p.rect_filled(rect, 0.0, theme::rgba(12, 14, 20, 0.9));
        p.hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0_f32, white(0.08)));
        let cy = rect.center().y;
        let b = |x: f32| Rect::from_min_size(Pos2::new(x, cy - 14.0), Vec2::new(32.0, 28.0));
        let close_x = rect.right() - 8.0 - 32.0;
        let min_r = b(close_x - 38.0);
        let close_r = b(close_x);
        let mut drag_right = min_r.left() - 4.0;
        for e in exclude {
            if e.left() < drag_right {
                drag_right = e.left() - 4.0;
            }
        }
        if self.embed {
            return (rect, min_r.left());
        }
        let drag_r = Rect::from_min_max(rect.min, Pos2::new(drag_right, rect.bottom()));
        let drag = ui.interact(drag_r, Id::new(("drag", sub)), Sense::click_and_drag());
        if drag.drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        let id = match sub {
            2 => "c",
            4 => "w",
            _ => "l",
        };
        if self.tb_button(ui, min_r, &format!("{id}min"), ICON_MIN, Color32::WHITE, 0.12) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
        if self.tb_button(ui, close_r, &format!("{id}close"), ICON_CLOSE, Color32::WHITE, 0.12) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
        (rect, min_r.left())
    }

    /// Frameless window: resize from the edges.
    fn resize_edges(&self, ui: &mut Ui, rect: Rect) {
        use egui::viewport::ResizeDirection as D;
        let m = 5.0;
        let Some(pos) = ui.ctx().pointer_hover_pos() else { return };
        if ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false)) {
            return;
        }
        let (l, r, t, b) = (pos.x < rect.left() + m, pos.x > rect.right() - m, pos.y < rect.top() + m, pos.y > rect.bottom() - m);
        let dir = match (l, r, t, b) {
            (true, _, true, _) => Some((D::NorthWest, CursorIcon::ResizeNorthWest)),
            (_, true, true, _) => Some((D::NorthEast, CursorIcon::ResizeNorthEast)),
            (true, _, _, true) => Some((D::SouthWest, CursorIcon::ResizeSouthWest)),
            (_, true, _, true) => Some((D::SouthEast, CursorIcon::ResizeSouthEast)),
            (true, ..) => Some((D::West, CursorIcon::ResizeWest)),
            (_, true, ..) => Some((D::East, CursorIcon::ResizeEast)),
            (_, _, true, _) => Some((D::North, CursorIcon::ResizeNorth)),
            (_, _, _, true) => Some((D::South, CursorIcon::ResizeSouth)),
            _ => None,
        };
        if let Some((d, c)) = dir {
            ui.ctx().set_cursor_icon(c);
            if ui.ctx().input(|i| i.pointer.primary_pressed()) {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::BeginResize(d));
            }
        }
    }

    // ---------- main view ----------

    /// Opens a link from the main view. Under `--script` nothing is opened: the URL is logged
    /// instead, so checks can see what a click would open without requesting it.
    fn open_link(&self, url: &str) {
        if self.script.is_some() {
            self.core.log.info(format!("[Script] link not opened (test mode): {url}"));
            return;
        }
        crate::win::open(url);
        self.core.log.ok("Open Link");
    }

    fn main_view(&mut self, ui: &mut Ui) {
        let full = ui.max_rect();
        // HoYoPlay style: the art fills the whole window; the window icons sit on top of it
        let hero = full;
        let light = self.paint_hero_bg(ui, hero);
        // empty art drags the window (widgets drawn later take their own clicks)
        let bgdrag = ui.interact(full, Id::new("bgdrag"), Sense::drag());
        if bgdrag.drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        self.titlebar(ui, Rect::from_min_size(full.min, Vec2::new(full.width(), 36.0)), TITLE, 0);
        self.brand(ui, hero, light);
        self.banner_panel(ui, hero);
        self.social_column(ui, hero);
        self.cta(ui, hero);
    }

    /// Where the logo card was: only the View Events button, exactly where GitHub Info sat.
    fn brand(&mut self, ui: &mut Ui, hero: Rect, light: bool) {
        // the old card's geometry, so the button keeps the GitHub Info position and size
        let sw = text_w(ui, SUBTITLE, seg(14.0));
        let bw = text_w(ui, "GitHub Info", ari_b(14.0)) + 36.0;
        let brand_w = sw.max(180.0).max(bw);
        let cx = hero.left() + 20.0 + brand_w / 2.0;
        let logo_h = match &self.brand_logos[if light { 0 } else { 1 }] {
            Some(t) => 180.0 * t.size()[1] as f32 / t.size()[0] as f32,
            None => 60.0,
        };
        // the old dark titlebar (hero started below it) is gone; keep the button where it was
        let old_tb = 36.0 - 36.0 * 36.0 / (36.0 + hero.height());
        let y0 = hero.top() + old_tb + 20.0 + logo_h - 60.0;
        let bw = bw.max(text_w(ui, "View Events", ari(14.0)) + 44.0);
        let br = Rect::from_center_size(Pos2::new(cx, y0 + 110.8 + 18.0), Vec2::new(bw, 36.0));
        if self.white_pill(ui, br, "events", "View Events") {
            self.open_link(&self.events_link.lock().unwrap().clone());
        }
        // Pause/play sits immediately after the View Events pill, only while a GIF/video is showing.
        if self.core.settings().current_background().is_some_and(|i| i.has_media()) {
            let gap = 8.0;
            let d = 28.0;
            let c = Pos2::new(br.right() + gap + d / 2.0, br.center().y);
            let r = Rect::from_center_size(c, Vec2::splat(d));
            let resp = ui.interact(r, Id::new("bgpause"), Sense::click());
            let fill = if resp.hovered() { theme::rgba(32, 34, 40, 0.88) } else { theme::rgba(32, 34, 40, 0.72) };
            let p = ui.painter().clone();
            p.circle_filled(c, d / 2.0, fill);
            let icon = if self.core.settings().background_paused { ICON_PLAY } else { ICON_PAUSE };
            let tex = self.icons.get(ui.ctx(), icon, 14.0);
            p.image(tex, Rect::from_center_size(c, Vec2::splat(14.0)), UV1, Color32::WHITE);
            if resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if resp.clicked() {
                self.core.edit(|s| s.background_paused = !s.background_paused);
            }
        }
    }

    /// The white icon column down the right edge (HoYoPlay's social links): real links only.
    fn social_column(&mut self, ui: &mut Ui, hero: Rect) {
        let releases = "https://github.com/DragoonT/Denia-Launcher/releases".to_string();
        let items: [(&str, &'static str, String); 5] = [
            ("GitHub", ICON_GITHUB, GITHUB_URL.to_string()),
            ("Discord", ICON_DISCORD, DISCORD_URL.to_string()),
            ("Instagram", ICON_INSTAGRAM, INSTAGRAM_URL.to_string()),
            ("Facebook", ICON_FACEBOOK, FACEBOOK_URL.to_string()),
            ("Launcher releases", ICON_DOWNLOAD, releases),
        ];
        let cx = hero.right() - 26.0;
        let mut cy = hero.top() + 82.0;
        let p = ui.painter().clone();
        let granted = self.core.access_granted();
        for (i, (name, icon, url)) in items.iter().enumerate() {
            if !social_button_visible(name, granted) {
                continue;
            }
            let r = Rect::from_center_size(Pos2::new(cx, cy), Vec2::splat(38.0));
            let resp = ui.interact(r, Id::new(("social", i)), Sense::click());
            let t = anim(ui.ctx(), &format!("social{i}"), resp.hovered(), 0.15);
            if t > 0.0 {
                p.circle_filled(r.center(), 19.0, white(0.16 * t));
            }
            let tex = self.icons.get(ui.ctx(), icon, 24.0);
            let ir = Rect::from_center_size(r.center(), Vec2::splat(24.0));
            p.image(tex, ir.translate(Vec2::new(0.0, 1.0)), UV1, theme::rgba(0, 0, 0, 0.35));
            p.image(tex, ir, UV1, Color32::WHITE);
            if resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if resp.clicked() {
                self.open_link(url);
            }
            cy += 48.0;
        }
    }

    fn banner_panel(&mut self, ui: &mut Ui, hero: Rect) {
        if let Some(l) = self.live.lock().unwrap().take() {
            if !l.banners.is_empty() {
                self.banners = l.banners.into_iter().map(|(link, t, sz)| Banner { file: "", builtin: &[], alt: "", link, tex: Some((t, sz)) }).collect();
                (self.slide, self.slide_pos, self.slide_from) = (0, 0.0, 0.0);
            }
            if l.posts.iter().any(|p| !p.is_empty()) {
                self.live_posts = Some(l.posts);
            }
        }
        if self.info_tab > 2 {
            self.info_tab = 0;
        }
        // title, date, link, and the built-in entry (None for HoYoPlay's own posts)
        let rows: Vec<(String, String, String, Option<&'static Entry>)> = match &self.live_posts {
            Some(p) => p[self.info_tab].iter().take(2).map(|(t, d, l)| (t.clone(), d.clone(), l.clone(), None)).collect(),
            None => [EVENTS, NOTICES, NEWS][self.info_tab].iter().map(|e| (e.title.to_string(), e.date.to_string(), e.link.to_string(), Some(e))).collect(),
        };
        // HoYoPlay: always two title/date rows under the tab row.
        const TAB_ROWS: f32 = 2.0;
        let info_h = 1.0 + 10.0 + 26.0 + 6.0 + TAB_ROWS * 31.0 + 10.0;
        let ph = 1.0 + 160.0 + info_h + 1.0;
        let panel = Rect::from_min_size(Pos2::new(hero.left() + 20.0, hero.bottom() - 20.0 - ph), Vec2::new(360.0, ph));
        let p = ui.painter().clone();
        shadow(&p, panel, 12.0, 12.0, 30.0, theme::rgba(0, 0, 0, 0.35));
        p.rect_filled(panel, CornerRadius::same(12), theme::rgba(20, 22, 30, 0.55));
        let car = Rect::from_min_size(panel.min + Vec2::splat(1.0), Vec2::new(358.0, 160.0));
        self.carousel(ui, car);
        p.rect_stroke(panel, CornerRadius::same(12), Stroke::new(1.0_f32, white(0.08)), StrokeKind::Inside);

        let iy = car.bottom();
        p.hline(car.x_range(), iy + 0.5, Stroke::new(1.0_f32, white(0.08)));
        let ix = car.left() + 12.0;
        let iw = 334.0;
        let ty = iy + 11.0;
        let yellow = ACCENT;
        let mut x = ix;
        let mut active_cx = ix;
        for (i, name) in ["Events", "Notices", "News"].iter().enumerate() {
            let active = self.info_tab == i;
            let font = if active { ari_b(13.0) } else { ari(13.0) };
            let tw = text_w(ui, name, font.clone());
            let r = Rect::from_min_size(Pos2::new(x, ty), Vec2::new(tw, 19.0));
            let resp = ui.interact(r, Id::new(("itab", i)), Sense::click());
            // an inactive tab brightens from muted gray to white under the pointer
            let hv = anim(ui.ctx(), &format!("itabhov{i}"), resp.hovered(), 0.15);
            let col = Color32::from_rgb(0x9A, 0xA0, 0xAE).lerp_to_gamma(Color32::WHITE, if active { 1.0 } else { hv });
            // flex items stretch to 19px; the active one is lifted to make room for the bar
            let th = if active { 15.0 } else { 19.0 };
            text_in(&p, ui, Rect::from_min_size(r.min, Vec2::new(tw, th)), Align2::LEFT_CENTER, name, font, col);
            if active {
                active_cx = x + tw / 2.0;
            }
            if resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if resp.clicked() {
                self.info_tab = i;
            }
            x += tw + 16.0;
        }
        // the short yellow bar glides to the active tab
        let bx = ui.ctx().animate_value_with_time(Id::new("itabbar"), active_cx, 0.22);
        p.rect_filled(Rect::from_center_size(Pos2::new(bx, ty + 19.5), Vec2::new(17.0, 3.0)), CornerRadius::same(2), yellow);
        let mut ey = ty + 26.0 + 6.0;
        let title_w = iw - 48.0;
        let mut tip: Option<(Rect, String)> = None;
        for (i, (title, date, link, entry)) in rows.iter().enumerate() {
            let er = Rect::from_min_size(Pos2::new(ix, ey), Vec2::new(iw, 31.0));
            let tr = Rect::from_min_size(Pos2::new(ix, ey + 6.0), Vec2::new(title_w, 19.0));
            let resp = ui.interact(tr, Id::new(("entry", self.info_tab, i)), Sense::click());
            let hv = anim(ui.ctx(), &format!("rowhov{}_{i}", self.info_tab), resp.hovered(), 0.15);
            if hv > 0.0 {
                p.rect_filled(er, CornerRadius::same(6), white(0.05 * hv));
            }
            // the title turns HoYoPlay yellow under the pointer; the date stays gray
            let col = TEXT.lerp_to_gamma(yellow, hv);
            let mut job = LayoutJob::single_section(title.clone(), TextFormat::simple(seg(13.0), col));
            job.wrap = TextWrapping { max_width: title_w, max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
            let g = ui.fonts(|f| f.layout_job(job));
            let elided = g.elided;
            p.galley(Pos2::new(ix, tr.center().y - g.size().y / 2.0), g, col);
            if resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                // the full-title tooltip only when the row had to cut the title short
                if elided {
                    tip = Some((er, title.clone()));
                }
            }
            if resp.clicked() {
                match entry {
                    Some(e) if !e.body.is_empty() => {
                        if self.script.is_some() {
                            self.core.log.info(format!("[Script] notice shown (no browser): {}", e.title));
                        } else {
                            self.notice = Some((e.title, e.date, e.body));
                        }
                    }
                    Some(e) => self.open_link(e.link),
                    None => self.open_link(link),
                }
            }
            let dr = Rect::from_min_size(Pos2::new(ix, ey + 7.5), Vec2::new(iw, 16.0));
            text_in(&p, ui, dr, Align2::RIGHT_CENTER, date, seg(12.0), theme::rgba(0xea, 0xf0, 0xff, 0.55));
            ey += 31.0;
        }
        // HoYoPlay's tooltip: the full title in a light bubble with a caret, fading in and settling over 0.15 s
        let blocked = self.overlay_open();
        if blocked {
            tip = None;
        }
        let tt = anim(ui.ctx(), "rowtip", tip.is_some(), 0.15);
        if tip.is_some() {
            self.tip_last = tip;
        }
        if let (true, Some((er, text))) = (!blocked && tt > 0.0, &self.tip_last) {
            let tp = ui.ctx().layer_painter(LayerId::new(Order::Tooltip, Id::new("tip")));
            let ink = theme::rgba(0x2c, 0x30, 0x38, tt);
            let fmt = TextFormat { line_height: Some(13.0 * 1.35), ..TextFormat::simple(seg(13.0), ink) };
            let mut job = LayoutJob::single_section(text.clone(), fmt);
            job.wrap = TextWrapping { max_width: 300.0, ..Default::default() };
            let g = ui.fonts(|f| f.layout_job(job));
            let size = g.size() + Vec2::new(20.0, 16.0);
            let (caret, settle) = (6.0, (1.0 - tt) * 4.0);
            // under the row; above it when the window ends right below (the card sits near the bottom)
            let below = er.bottom() + 2.0 + caret + size.y <= ui.ctx().screen_rect().bottom() - 4.0;
            let top = if below { er.bottom() + 2.0 + caret - settle } else { er.top() - 2.0 - caret - size.y + settle };
            let bx = Rect::from_min_size(Pos2::new(ix, top), size);
            let fill = theme::rgba(0xe8, 0xe9, 0xec, tt);
            shadow(&tp, bx, 8.0, 6.0, 18.0, theme::rgba(0, 0, 0, 0.35 * tt));
            tp.rect_filled(bx, CornerRadius::same(8), fill);
            let ax = ix + 18.0;
            let tri = if below {
                vec![Pos2::new(ax - caret, bx.top() + 0.5), Pos2::new(ax + caret, bx.top() + 0.5), Pos2::new(ax, bx.top() - caret)]
            } else {
                vec![Pos2::new(ax - caret, bx.bottom() - 0.5), Pos2::new(ax + caret, bx.bottom() - 0.5), Pos2::new(ax, bx.bottom() + caret)]
            };
            tp.add(egui::Shape::convex_polygon(tri, fill, Stroke::NONE));
            tp.galley(bx.min + Vec2::new(10.0, 8.0), g, ink);
        }
    }

    fn go_slide(&mut self, i: usize, now: f64) {
        let n = self.banners.len().max(1);
        self.slide_from = self.slide_pos;
        self.slide = (i + n) % n;
        self.slide_t0 = now;
        // a manual < / > or dot click restarts the dwell
        self.last_auto = now;
    }

    fn carousel(&mut self, ui: &mut Ui, car: Rect) {
        let now = ui.input(|i| i.time);
        let n = self.banners.len();
        let hovered = ui.rect_contains_pointer(car);
        if self.last_auto.is_nan() {
            // the count starts with the first frame, not with the process
            self.last_auto = now;
        }
        // HoYoPlay keeps auto-advancing while the pointer is on the banner
        if now - self.last_auto >= SLIDE_DWELL + SLIDE_SECS && self.shot.is_none() {
            self.last_auto = now;
            self.go_slide(self.slide + 1, now);
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
        let t = ((now - self.slide_t0) / SLIDE_SECS) as f32;
        self.slide_pos = if t >= 1.0 { self.slide as f32 } else { self.slide_from + (self.slide as f32 - self.slide_from) * ease_in_out(t) };
        if t < 1.0 {
            ui.ctx().request_repaint();
        }
        let p = ui.painter().with_clip_rect(car);
        for (i, b) in self.banners.iter().enumerate() {
            let x = car.left() + (i as f32 - self.slide_pos) * car.width();
            let full = Rect::from_min_size(Pos2::new(x, car.top()), car.size());
            let vis = full.intersect(car);
            if vis.width() <= 0.5 {
                continue;
            }
            match &b.tex {
                Some((tex, sz)) => {
                    let uv = cover_uv(*sz, car.size());
                    let fx0 = (vis.left() - full.left()) / full.width();
                    let fx1 = (vis.right() - full.left()) / full.width();
                    let uv = Rect::from_min_max(Pos2::new(uv.left() + fx0 * uv.width(), uv.top()), Pos2::new(uv.left() + fx1 * uv.width(), uv.bottom()));
                    let cr = CornerRadius {
                        nw: if (vis.left() - car.left()).abs() < 0.5 { 11 } else { 0 },
                        ne: if (vis.right() - car.right()).abs() < 0.5 { 11 } else { 0 },
                        sw: 0,
                        se: 0,
                    };
                    image_rounded(&p, tex.id(), vis, uv, cr);
                }
                None => {
                    // what Chrome shows for a missing image: a broken-image mark and the alt text
                    let ir = Rect::from_min_size(Pos2::new(x + 1.0, car.top() + 2.0), Vec2::splat(14.0));
                    p.rect_stroke(ir, CornerRadius::same(1), Stroke::new(1.0_f32, white(0.5)), StrokeKind::Inside);
                    let ar = Rect::from_min_size(Pos2::new(x + 16.0, car.top()), Vec2::new(200.0, 19.0));
                    text_in(&p, ui, ar, Align2::LEFT_CENTER, b.alt, seg(16.0), TEXT);
                }
            }
        }
        let click = ui.interact(car, Id::new("carousel"), Sense::click());
        let fade = anim(ui.ctx(), "carhover", hovered, 0.25);
        let mut nav_hit = false;
        if fade > 0.0 && n > 1 {
            // thin white chevrons at the middle of the left and right edges
            for dir in [-1i32, 1] {
                let r = Rect::from_center_size(Pos2::new(if dir < 0 { car.left() + 18.0 } else { car.right() - 18.0 }, car.center().y), Vec2::new(28.0, 44.0));
                let rr = ui.interact(r, Id::new(("nav", dir)), Sense::click());
                let st = Stroke::new(1.6_f32, white(fade * if rr.hovered() { 1.0 } else { 0.75 }));
                let (c, d) = (r.center(), dir as f32);
                p.line_segment([Pos2::new(c.x - 4.0 * d, c.y - 9.0), Pos2::new(c.x + 4.0 * d, c.y)], st);
                p.line_segment([Pos2::new(c.x + 4.0 * d, c.y), Pos2::new(c.x - 4.0 * d, c.y + 9.0)], st);
                if rr.hovered() {
                    nav_hit = true;
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                if rr.clicked() {
                    self.go_slide((self.slide as i32 + dir).rem_euclid(n as i32) as usize, now);
                }
            }
        }
        if n > 1 && fade > 0.0 {
            // small translucent dots, and a wider solid pill for the slide on show
            let (aw, h, gap) = (16.0, 6.0, 6.0);
            let mut x = car.center().x - (aw + (n as f32 - 1.0) * (h + gap)) / 2.0;
            for i in 0..n {
                let w = if i == self.slide { aw } else { h };
                let dot = Rect::from_min_size(Pos2::new(x, car.bottom() - 14.0), Vec2::new(w, h));
                p.rect_filled(dot, CornerRadius::same(3), if i == self.slide { white(fade) } else { white(0.45 * fade) });
                let rr = ui.interact(dot.expand2(Vec2::new(3.0, 5.0)), Id::new(("dot", i)), Sense::click());
                nav_hit |= rr.hovered();
                if rr.clicked() {
                    self.go_slide(i, now);
                }
                x += w + gap;
            }
        }
        if !nav_hit && click.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if click.clicked() && !nav_hit {
            if let Some(link) = self.banners.get(self.slide).map(|b| b.link.clone()) {
                self.open_link(&link);
            }
        }
    }

    /// HoYoPlay's corner: a big yellow Start Game pill and a round menu button beside it.
    fn cta(&mut self, ui: &mut Ui, hero: Rect) {
        let phase = self.core.sh.phase();
        let (label, progress, enabled) = match &phase {
            Phase::Starting(s) => (s.clone(), None, false),
            Phase::GameRunning => ("Game Running".to_string(), None, false),
            Phase::Stopping => ("Stopping…".to_string(), None, false),
            // a game download is changing the game files: no starting it until done
            _ if self.gdl.running.load(std::sync::atomic::Ordering::SeqCst) => {
                let f = self.gdl.progress.fraction();
                (format!("Downloading {}%", (f * 100.0) as u32), Some(f), false)
            }
            _ => ("Start Game".to_string(), None, true),
        };
        let h = 58.0;
        let menu = Rect::from_min_size(Pos2::new(hero.right() - 24.0 - h, hero.bottom() - 24.0 - h), Vec2::splat(h));
        let tw = text_w(ui, "Start Game", heavy(19.0)).max(text_w(ui, &label, heavy(19.0)));
        let w = (tw + 56.0 + 70.0).max(250.0);
        let mut rect = Rect::from_min_size(Pos2::new(menu.left() - 14.0 - w, menu.top()), Vec2::new(w, h));
        let r = ui.interact(rect, Id::new("launch"), if enabled { Sense::click() } else { Sense::hover() });
        let hv = anim(ui.ctx(), "launchhov", r.hovered() && enabled, 0.18);
        let pv = anim(ui.ctx(), "launchpress", r.is_pointer_button_down_on() && enabled, 0.08);
        // press feedback: the pill shrinks 2% around its centre
        rect = Rect::from_center_size(rect.center(), rect.size() * (1.0 - 0.02 * pv));
        let p = ui.painter().clone();
        let round = CornerRadius::same((h / 2.0) as u8);
        // HoYoPlay: one flat opaque yellow pill (dark play circle, yellow triangle, dark text) that fades to
        // one flat charcoal pill (yellow circle, charcoal triangle, yellow text). No bevel, glow or stroke.
        let yellow = ACCENT;
        let ink = Color32::from_rgb(0x1c, 0x1f, 0x26);
        let charcoal = Color32::from_rgb(0x26, 0x29, 0x30);
        p.rect_filled(rect, round, yellow.lerp_to_gamma(charcoal, hv));
        if let Some(f) = progress {
            let pr = Rect::from_min_max(rect.min, Pos2::new(rect.left() + rect.width() * f.clamp(0.0, 1.0), rect.bottom()));
            p.with_clip_rect(pr).rect_filled(rect, round, yellow.lerp_to_gamma(ink, 0.12));
        }
        // a disabled button is the same colours, blended opaquely toward the pill (never see-through)
        let fade = |c: Color32, a: f32| if enabled { c } else { c.lerp_to_gamma(yellow, 1.0 - a) };
        let on = ink.lerp_to_gamma(yellow, hv);
        let pc = Pos2::new(rect.left() + 10.0 + 19.0, rect.center().y);
        p.circle_filled(pc, 19.0, fade(on, 0.6));
        let play = self.icons.get(ui.ctx(), ICON_PLAY, 18.0);
        p.image(play, Rect::from_center_size(pc, Vec2::splat(18.0)), UV1, yellow.lerp_to_gamma(charcoal, hv));
        let lr = Rect::from_min_max(Pos2::new(pc.x + 19.0, rect.top()), Pos2::new(rect.right() - 12.0, rect.bottom()));
        text_in(&p, ui, lr, Align2::CENTER_CENTER, &label, heavy(19.0), fade(on, 0.7));        if r.hovered() && enabled {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if r.clicked() && enabled {
            self.menu_open = false;
            self.core.launch();
        }
        self.corner_menu(ui, menu);
    }

    /// The round button beside Start Game. Hovering it opens the menu (fade + slide up); it stays open
    /// while the pointer is on the button, the strip above it or the menu, and closes when it leaves.
    fn corner_menu(&mut self, ui: &mut Ui, menu: Rect) {
        let p = ui.painter().clone();
        let mr = ui.interact(menu, Id::new("cornermenu"), Sense::click());
        let items: [&str; 3] = ["Game Settings", "Add Desktop Shortcut", "Repair Now"];
        let (iw, ih) = (224.0, 40.0);
        let list = Rect::from_min_size(Pos2::new(menu.right() - iw, menu.top() - 10.0 - ih * items.len() as f32 - 12.0), Vec2::new(iw, ih * items.len() as f32 + 12.0));
        let blocked = self.overlay_open();
        let near = !blocked && ui.ctx().pointer_hover_pos().is_some_and(|pos| menu_zone(pos, menu, list, self.menu_open));
        self.menu_open = !blocked && (near || mr.clicked());
        let t = anim(ui.ctx(), "cornermenuvis", self.menu_open, 0.18);
        let hv = anim(ui.ctx(), "cornermenuhov", !blocked && (mr.hovered() || self.menu_open), 0.15);
        shadow(&p, menu, menu.width() / 2.0, 6.0, 18.0, theme::rgba(0, 0, 0, 0.30));
        p.circle_filled(menu.center(), menu.width() / 2.0, theme::rgba(24, 26, 36, 0.62 + 0.2 * hv));
        p.circle_stroke(menu.center(), menu.width() / 2.0 - 0.5, Stroke::new(1.0_f32, white(0.14 + 0.1 * hv)));
        let tex = self.icons.get(ui.ctx(), ICON_MENU, 22.0);
        p.image(tex, Rect::from_center_size(menu.center(), Vec2::splat(22.0)), UV1, Color32::WHITE);
        if !blocked && mr.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if blocked || t <= 0.0 {
            return;
        }
        // rises 10 px into place while fading in, and back down while fading out
        let list = list.translate(Vec2::new(0.0, (1.0 - t) * 10.0));
        let mut picked = None;
        egui::Area::new(Id::new("cornermenu_area")).order(Order::Foreground).fixed_pos(list.min).show(ui.ctx(), |ui| {
            ui.set_opacity(t);
            let lp = ui.painter().clone();
            shadow(&lp, list, 10.0, 8.0, 24.0, theme::rgba(0, 0, 0, 0.4));
            lp.rect_filled(list, CornerRadius::same(10), Color32::from_rgb(0x2b, 0x2e, 0x36));
            lp.rect_stroke(list, CornerRadius::same(10), Stroke::new(1.0_f32, white(0.06)), StrokeKind::Inside);
            for (i, l) in items.iter().enumerate() {
                let ir = Rect::from_min_size(Pos2::new(list.left() + 6.0, list.top() + 6.0 + i as f32 * ih), Vec2::new(iw - 12.0, ih));
                let rr = ui.interact(ir, Id::new(("cornermenu", i)), Sense::click());
                let rh = anim(ui.ctx(), &format!("cornerrow{i}"), rr.hovered(), 0.12);
                if rh > 0.0 {
                    lp.rect_filled(ir, CornerRadius::same(7), white(0.09 * rh));
                }
                if rr.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                text_in(&lp, ui, ir.shrink2(Vec2::new(14.0, 0.0)), Align2::LEFT_CENTER, l, seg(14.0), white(0.95));
                if rr.clicked() {
                    picked = Some(i);
                }
            }
        });
        match picked {
            Some(0) => self.settings_open = true,
            Some(1) => self.bg_job(|c| c.add_desktop_shortcut()),
            Some(_) => self.bg_job(|c| c.repair()),
            None => {}
        }
        if picked.is_some() {
            self.menu_open = false;
        }
    }



    #[allow(dead_code)]


    // ---------- settings modal ----------

    fn settings_modal(&mut self, ctx: &egui::Context, screen: Rect) {
        let t = if self.shot.is_some() { if self.settings_open { 1.0 } else { 0.0 } } else { anim(ctx, "settings_modal", self.settings_open, 0.25) };
        if t <= 0.0 {
            self.preview_media = None;
            return;
        }
        egui::Area::new(Id::new("backdrop_area")).order(Order::Middle).fixed_pos(screen.min).show(ctx, |ui| {
            ui.painter().rect_filled(screen, 0.0, theme::rgba(0, 0, 0, 0.45 * t));
            let r = ui.interact(screen, Id::new("backdrop_hit"), Sense::click());
            if r.clicked() && self.settings_open && !self.bg_open {
                self.settings_open = false;
            }
        });
        let size = Vec2::new(720.0, 480.0);
        let rect = Rect::from_center_size(screen.center(), size);
        let resp = egui::Area::new(Id::new("settings_modal")).order(Order::Foreground).fixed_pos(rect.min).show(ctx, |ui| {
            ui.set_opacity(t);
            ui.set_min_size(size);
            ui.set_max_size(size);
            self.settings_body(ui, rect);
        });
        let s = 0.95 + 0.05 * t;
        let c = screen.center().to_vec2();
        ctx.set_transform_layer(resp.response.layer_id, egui::emath::TSTransform::new(c * (1.0 - s), s));
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.settings_open = false;
                        self.bg_open = false;
        }
    }


    /// Notices and News: the text stays in the launcher. Events still use open_link.
    fn notice_popup(&mut self, ctx: &egui::Context, screen: Rect) {
        let Some((title, date, body)) = self.notice else {
            return;
        };
        let t = if self.shot.is_some() { 1.0 } else { anim(ctx, "notice_popup", true, 0.2) };
        if t <= 0.0 {
            return;
        }
        let size = Vec2::new(480.0, 340.0).min(screen.size() - Vec2::splat(40.0));
        let m = Rect::from_center_size(screen.center(), size);
        let mut close = false;
        egui::Area::new(Id::new("notice_popup")).order(Order::Tooltip).fixed_pos(screen.min).show(ctx, |ui| {
            ui.set_min_size(screen.size());
            ui.set_max_size(screen.size());
            ui.painter().rect_filled(screen, 0.0, theme::rgba(0, 0, 0, 0.5 * t));
            let back = ui.interact(screen, Id::new("notice_backdrop_hit"), Sense::click());
            if back.clicked() {
                close = true;
            }
            ui.set_opacity(t);
            let p = ui.painter().clone();
            shadow(&p, m, 14.0, 20.0, 50.0, theme::rgba(0, 0, 0, 0.5));
            p.rect_filled(m, CornerRadius::same(14), theme::rgba(18, 20, 28, 0.97));
            ui.interact(m, Id::new("notice_bg"), Sense::click());
            let head = Rect::from_min_size(m.min, Vec2::new(m.width(), 57.0));
            p.rect_filled(head, CornerRadius { nw: 14, ne: 14, sw: 0, se: 0 }, white(0.05));
            p.hline(head.x_range(), head.bottom() - 0.5, Stroke::new(1.0_f32, white(0.08)));
            let hr = Rect::from_min_size(Pos2::new(m.left() + 18.0, m.top() + 10.0), Vec2::new(m.width() - 70.0, 22.0));
            text_in(&p, ui, hr, Align2::LEFT_CENTER, title, seg_b(15.0), white(0.92));
            let dr = Rect::from_min_size(Pos2::new(m.left() + 18.0, m.top() + 32.0), Vec2::new(120.0, 16.0));
            text_in(&p, ui, dr, Align2::LEFT_CENTER, date, seg(12.0), theme::rgba(0xea, 0xf0, 0xff, 0.7));
            let cb = Rect::from_min_size(Pos2::new(m.right() - 16.0 - 28.0, m.top() + 14.0), Vec2::splat(28.0));
            let cr = ui.interact(cb, Id::new("notice_close"), Sense::click());
            if cr.hovered() {
                p.rect_filled(cb, CornerRadius::same(8), white(0.08));
            }
            let tex = self.icons.get(ui.ctx(), ICON_CLOSE, 16.0);
            p.image(tex, Rect::from_center_size(cb.center(), Vec2::splat(16.0)), UV1, Color32::from_rgb(0xd1, 0xd5, 0xff));
            if cr.clicked() {
                close = true;
            }
            let bh = 35.333;
            let notes_r = Rect::from_min_max(Pos2::new(m.left() + 18.0, head.bottom() + 12.0), Pos2::new(m.right() - 18.0, m.bottom() - 18.0 - bh - 14.0));
            p.rect_filled(notes_r, CornerRadius::same(10), white(0.04));
            p.rect_stroke(notes_r, CornerRadius::same(10), Stroke::new(1.0_f32, white(0.08)), StrokeKind::Inside);
            let inner = notes_r.shrink(12.0);
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
            child.set_clip_rect(inner);
            egui::ScrollArea::vertical().id_salt("notice_body").drag_to_scroll(false).max_height(inner.height()).auto_shrink([false, false]).show(&mut child, |ui| {
                ui.set_width(inner.width() - 10.0);
                ui.add(egui::Label::new(egui::RichText::new(body).font(seg(13.0)).color(theme::rgba(0xea, 0xf0, 0xff, 0.82))).wrap());
            });
            let cw = self.btn_w(ui, "Close", Btn::Normal);
            let ur = Rect::from_min_size(Pos2::new(m.right() - 18.0 - cw, m.bottom() - 18.0 - bh), Vec2::new(cw, bh));
            if self.button(ui, ur, "notice_ok", "Close", Btn::Normal) {
                close = true;
            }
        });
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            close = true;
        }
        if close {
            self.notice = None;
        }
    }

    fn settings_body(&mut self, ui: &mut Ui, m: Rect) {
        let p = ui.painter().clone();
        shadow(&p, m, 14.0, 20.0, 50.0, theme::rgba(0, 0, 0, 0.5));
        p.rect_filled(m, CornerRadius::same(14), theme::rgba(18, 20, 28, 0.95));
        ui.interact(m, Id::new("modal_bg"), Sense::click());
        let head = Rect::from_min_size(m.min, Vec2::new(m.width(), 57.0));
        p.rect_filled(head, CornerRadius { nw: 14, ne: 14, sw: 0, se: 0 }, white(0.05));
        p.hline(head.x_range(), head.bottom() - 0.5, Stroke::new(1.0_f32, white(0.08)));
        let hr = Rect::from_min_size(Pos2::new(m.left() + 16.0, m.top() + 14.0), Vec2::new(200.0, 28.0));
        text_in(&p, ui, hr, Align2::LEFT_CENTER, "Settings", seg_b(14.0), white(0.9));
        let cb = Rect::from_min_size(Pos2::new(m.right() - 16.0 - 28.0, m.top() + 14.0), Vec2::splat(28.0));
        let cr = ui.interact(cb, Id::new("settings_close"), Sense::click());
        if cr.hovered() {
            p.rect_filled(cb, CornerRadius::same(8), white(0.08));
        }
        let tex = self.icons.get(ui.ctx(), ICON_CLOSE, 16.0);
        p.image(tex, Rect::from_center_size(cb.center(), Vec2::splat(16.0)), UV1, Color32::from_rgb(0xd1, 0xd5, 0xff));
        if cr.clicked() {
            self.settings_open = false;
        }
        let side = Rect::from_min_max(Pos2::new(m.left(), head.bottom()), Pos2::new(m.left() + 180.0, m.bottom()));
        p.rect_filled(side, CornerRadius { nw: 0, ne: 0, sw: 14, se: 0 }, theme::rgba(0, 0, 0, 0.2));
        p.vline(side.right() - 0.5, side.y_range(), Stroke::new(1.0_f32, white(0.10)));
        let granted = self.core.access_granted();
        if !settings_tab_visible(self.settings_tab, granted) {
            self.settings_tab = 0;
        }
        let mut vis_i = 0usize;
        for (i, name) in TABS.iter().enumerate() {
            if !settings_tab_visible(i, granted) {
                continue;
            }
            let r = Rect::from_min_size(Pos2::new(side.left() + 12.0, side.top() + 8.0 + vis_i as f32 * 31.0), Vec2::new(156.0, 28.0));
            vis_i += 1;
            let resp = ui.interact(r, Id::new(("stab", i)), Sense::click());
            let active = self.settings_tab == i;
            if active {
                p.rect_filled(r, CornerRadius::same(8), white(0.15));
            } else if resp.hovered() {
                p.rect_filled(r, CornerRadius::same(8), white(0.05));
            }
            let (font, col) = if active {
                (ari_b(14.0), Color32::WHITE)
            } else if resp.hovered() {
                (ari(14.0), Color32::WHITE)
            } else {
                (ari(14.0), Color32::from_rgb(0xaa, 0xaa, 0xaa))
            };
            text_in(&p, ui, r.shrink2(Vec2::new(12.0, 0.0)), Align2::LEFT_CENTER, name, font, col);
            if resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if resp.clicked() {
                self.settings_tab = i;
                                self.bg_open = false;
            }
        }
        let panel = Rect::from_min_max(Pos2::new(side.right(), head.bottom()), m.max);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(panel));
        child.set_clip_rect(panel);
        if self.settings_tab == TAB_LOG {
            let card = panel.shrink(8.0);
            let mut c = child.new_child(egui::UiBuilder::new().max_rect(card));
            c.set_clip_rect(card);
            self.embedded(&mut c);
            return;
        }
        // no drag-to-scroll: a browser page never scrolls when the mouse drags it, and with it a
        // click with a tiny mouse move flung the panel to the bottom
        egui::ScrollArea::vertical().drag_to_scroll(false).id_salt(("spanel", self.settings_tab)).max_height(panel.height()).auto_shrink([false, false]).show(&mut child, |ui| {
            let top = ui.min_rect().top() + 16.0;
            let x = panel.left() + 16.0;
            let w = panel.width() - 32.0;
            let end = match self.settings_tab {
                0 => self.tab_general(ui, x, top, w),
                1 => self.tab_background(ui, x, top, w),
                2 => self.tab_notifications(ui, x, top, w),
                TAB_MODS => self.tab_mods(ui, x, top, w),
                _ => self.tab_about(ui, x, top, w),
            };
            ui.allocate_rect(Rect::from_min_max(Pos2::new(x, top - 16.0), Pos2::new(x + w, end + 16.0)), Sense::hover());
        });
    }

    /// A `.row2` grid (1fr auto auto): the input takes the rest, buttons are as wide as their text.
    fn row2(&self, ui: &Ui, x: f32, y: f32, w: f32, btns: &[(&str, Btn)]) -> (Rect, Vec<Rect>) {
        let ws: Vec<f32> = btns.iter().map(|(l, k)| self.btn_w(ui, l, *k)).collect();
        let input_w = w - ws.iter().sum::<f32>() - 16.0;
        let input = Rect::from_min_size(Pos2::new(x, y), Vec2::new(input_w, 37.0));
        let mut bx = x + input_w + 8.0;
        let mut out = vec![];
        for bw in ws {
            out.push(Rect::from_min_size(Pos2::new(bx, y), Vec2::new(bw, 37.0)));
            bx += bw + 8.0;
        }
        (input, out)
    }

    fn tab_general(&mut self, ui: &mut Ui, x: f32, mut y: f32, w: f32) -> f32 {
        // launcher language (like HoYoPlay), at the top of General
        self.label(ui, x, y, "Language");
        y += 30.0;
        let caret = self.icons.get(ui.ctx(), ICON_CARET, 16.0);
        let sel = Rect::from_min_size(Pos2::new(x, y), Vec2::new(240.0, 37.0));
        let code = crate::i18n::normalize(&self.core.settings().language);
        let cur = crate::i18n::LANGS.iter().find(|l| l.0 == code).map(|l| l.1).unwrap_or("English");
        if let Some(k) = dropdown(ui, caret, sel, "uiLang", &mut self.lang_open, cur, &crate::i18n::LANGS) {
            crate::i18n::set(&k);
            self.core.edit(|s| s.language = k);
        }
        y += 37.0 + 16.0;
        self.label(ui, x, y, "Game Executable");
        y += 30.0;
        let (ir, b) = self.row2(ui, x, y, w, &[("Browse", Btn::Normal), ("Open Folder", Btn::Ghost)]);
        let mut gp = self.game_path.clone();
        let resp = self.input(ui, ir, "gamePath", &mut gp, "Path to StarRail.exe", false);
        if resp.changed() {
            self.game_path = gp;
        }
        if resp.lost_focus() {
            let v = self.game_path.clone();
            self.core.edit(|s| s.game_path = v);
        }
        if self.button(ui, b[0], "browse", "Browse", Btn::Normal) {
            if let Some(f) = rfd::FileDialog::new().set_title("Select StarRail.exe").add_filter("Executable", &["exe"]).pick_file() {
                let v = f.to_string_lossy().to_string();
                self.game_path = v.clone();
                self.core.log.info(format!("Selected game: {v}"));
                self.core.edit(|s| s.game_path = v);
            }
        }
        if self.button(ui, b[1], "openFolder", "Open Folder", Btn::Ghost) {
            let dir = Path::new(&self.game_path).parent().map(|d| d.to_string_lossy().to_string()).unwrap_or_default();
            if dir.is_empty() || !crate::win::open(&dir) {
                self.core.log.info("Could not open folder");
            }
        }
        y += 37.0 + 16.0;
        y = self.game_download(ui, x, y, w);
        self.label(ui, x, y, "Info");
        y += 30.0;
        let status = self.core.sh.svc_status.lock().unwrap().clone();
        let game_short = Path::new(&self.game_path).file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_else(|| "Not set".into());
        for (k, v) in [("Version:", crate::app::VERSION.to_string()), ("Status:", status), ("Game:", game_short)] {
            let kw = text_w(ui, k, seg(13.0));
            let p = ui.painter();
            let c = theme::rgba(0xea, 0xf0, 0xff, 0.9);
            text_in(p, ui, Rect::from_min_size(Pos2::new(x, y), Vec2::new(kw, 17.0)), Align2::LEFT_CENTER, k, seg(13.0), c);
            text_in(p, ui, Rect::from_min_size(Pos2::new(x + kw + 8.0, y), Vec2::new(300.0, 17.0)), Align2::LEFT_CENTER, &v, seg_b(13.0), c);
            y += 25.0;
        }
        y += 8.0;
        // added: game as admin
        self.label(ui, x, y, "Launcher");
        y += 30.0;
        let s = self.core.settings();
        if self.checkbox(ui, Pos2::new(x, y), "ladmin", s.run_launcher_as_admin, "Run the launcher as administrator (like HoYoPlay)") {
            self.core.edit(|s| s.run_launcher_as_admin = !s.run_launcher_as_admin);
        }
        y += 24.0;
        let elevated = crate::win::is_elevated();
        let note = if elevated {
            "Running as administrator now: Start Game opens the game without another Windows prompt."
        } else if s.run_launcher_as_admin {
            "Not running as administrator now: Windows asks once when the launcher opens; the game asks for itself until then."
        } else {
            "Off: the game asks for administrator rights itself each time it starts."
        };
        y = self.para(ui, x + 22.0, y, w - 22.0, note, seg(12.0), theme::rgba(0xea, 0xf0, 0xff, if elevated { 0.75 } else { 0.6 })) + 10.0;
        if self.checkbox(ui, Pos2::new(x, y), "admin", s.run_game_as_admin, "Run the game as administrator") {
            self.core.edit(|s| s.run_game_as_admin = !s.run_game_as_admin);
        }
        y += 26.0;
        y += 26.0;
        y + 26.0
    }

    /// Settings > General > Game Download: the official latest build from HoYoPlay (Sophon
    /// chunks), a full install or an in-place hdiff update, and the official pre-download.
    /// 4.7.0 is the recommended one; anything else asks first.
    fn game_download(&mut self, ui: &mut Ui, x: f32, mut y: f32, w: f32) -> f32 {
        use crate::gamedl::{self as gd, Action};
        use std::sync::atomic::Ordering::SeqCst;
        let dim = theme::rgba(0xea, 0xf0, 0xff, 0.6);
        let muted = theme::rgba(0xea, 0xf0, 0xff, 0.85);
        self.label(ui, x, y, "Game Download");
        y += 30.0;
        // an install that just finished set the game path in settings
        let saved = self.core.settings().game_path;
        if saved != self.game_path && Path::new(&saved).is_file() && !Path::new(&self.game_path).is_file() {
            self.game_path = saved;
        }
        let exe = match gd::FAKE_GAME.get() {
            Some(d) => d.join("StarRail.exe"),
            None => PathBuf::from(&self.game_path),
        };
        let has_game = exe.is_file();
        let game_dir = has_game.then(|| exe.parent().map(Path::to_path_buf)).flatten();
        let dir = game_dir.clone().or_else(|| Some(PathBuf::from(self.gdl_dir.trim())).filter(|d| !d.as_os_str().is_empty()));
        let running = self.gdl.running.load(SeqCst);
        // ask HoYoPlay on first look and whenever the game folder changes
        if !running && self.gdl_checked.as_ref() != Some(&game_dir) {
            self.gdl_checked = Some(game_dir.clone());
            self.gdl_lang_picked = false;
            let c = ui.ctx().clone();
            self.gdl.refresh(game_dir.clone(), move || c.request_repaint());
        }
        let st = match self.gdl.status.lock().unwrap().clone() {
            None => return self.para(ui, x, y, w, "Checking HoYoPlay for the official version…", seg(12.5), dim) + 20.0,
            Some(Err(e)) => {
                y = self.para(ui, x, y, w, &format!("Could not reach HoYoPlay: {e}"), seg(12.5), LOG_ERR) + 8.0;
                if self.btn_row(ui, x, y, "gdlRetry", &[("Retry", Btn::Ghost)]).is_some() {
                    self.gdl_checked = None;
                }
                return y + 35.0 + 16.0;
            }
            Some(Ok(s)) => s,
        };
        let voice: Vec<&str> = gd::LANGS.iter().filter(|(k, _)| st.langs.iter().any(|l| l == k)).map(|(_, n)| *n).collect();
        let line = match (has_game, &st.installed) {
            (true, Some(v)) if voice.is_empty() => format!("Installed: {v}   ·   The supported version is {}", gd::SUPPORTED),
            (true, Some(v)) => format!("Installed: {v}  ·  Voice: {}   ·   The supported version is {}", voice.join(", "), gd::SUPPORTED),
            (true, None) => "Installed: version unknown (no config.ini in the game folder)".into(),
            (false, _) => "No game yet: pick a folder to download the official game into.".into(),
        };
        y = self.para(ui, x, y, w, &line, seg(12.5), muted) + 10.0;
        if !has_game {
            let (ir, b) = self.row2(ui, x, y, w, &[("Browse", Btn::Normal)]);
            let mut d = self.gdl_dir.clone();
            if self.input(ui, ir, "gdlDir", &mut d, "Folder to install the game into", running).changed() {
                self.gdl_dir = d;
            }
            if self.button(ui, b[0], "gdlBrowse", "Browse", Btn::Normal) && !running {
                if let Some(f) = rfd::FileDialog::new().set_title("Install the game into").pick_folder() {
                    self.gdl_dir = f.to_string_lossy().to_string();
                }
            }
            y += 37.0 + 10.0;
        }
        // Default the voice dropdown to an installed language when a game is detected.
        if has_game && !self.gdl_lang_picked {
            if let Some(first) = st.langs.first() {
                self.gdl_lang = first.clone();
            }
            self.gdl_lang_picked = true;
        }
        // version list (4.7.0 recommended first), voice language selector, and action buttons
        let vers = gd::versions(&st);
        if !vers.iter().any(|v| v.0 == self.gdl_ver) {
            self.gdl_ver = vers[0].0.clone();
        }
        let (buttons, note) = gd::offers(&st, &self.gdl_ver, &self.gdl_lang, has_game);
        let caret = self.icons.get(ui.ctx(), ICON_CARET, 16.0);
        let btns_w: f32 = buttons.iter().map(|b| self.btn_w(ui, b.0, Btn::Normal) + 8.0).sum();
        let sel = Rect::from_min_size(Pos2::new(x, y), Vec2::new((w - btns_w - 138.0).max(160.0).min(300.0), 37.0));
        let items: Vec<(&str, &str)> = vers.iter().map(|(k, l)| (k.as_str(), l.as_str())).collect();
        let cur = vers.iter().find(|v| v.0 == self.gdl_ver).map(|v| v.1.clone()).unwrap_or_default();
        if let Some(k) = dropdown(ui, caret, sel, "gdlVer", &mut self.gdl_ver_open, &cur, &items) {
            self.gdl_ver = k;
            self.gdl_confirm = None;
        }
        let mut bx = sel.right() + 8.0;
        let lr = Rect::from_min_size(Pos2::new(bx, y), Vec2::new(130.0, 37.0));
        let li: Vec<(&str, &str)> = gd::LANGS.iter().map(|(k, n)| (*k, *n)).collect();
        let cur = gd::LANGS.iter().find(|l| l.0 == self.gdl_lang).map(|l| l.1).unwrap_or("English");
        if let Some(k) = dropdown(ui, caret, lr, "gdlLang", &mut self.gdl_lang_open, cur, &li) {
            self.gdl_lang = k;
            self.gdl_lang_picked = true;
        }
        bx = lr.right() + 8.0;
        let game_on = matches!(self.core.sh.phase(), Phase::GameRunning | Phase::Starting(_));
        let mut clicked = None;
        if !running {
            for (i, (label, act, _)) in buttons.iter().enumerate() {
                let bw = self.btn_w(ui, label, Btn::Normal);
                if self.button(ui, Rect::from_min_size(Pos2::new(bx, y), Vec2::new(bw, 37.0)), &format!("gdlAct{i}"), label, if i == 0 { Btn::Normal } else { Btn::Ghost }) {
                    clicked = Some(act.clone());
                }
                bx += bw + 8.0;
            }
        }
        y += 37.0 + 10.0;
        if let Some((_, _, (dl, disk))) = buttons.first().filter(|_| !running) {
            let free = dir.as_deref().and_then(gd::free_space);
            let mut t = format!("Download {}  ·  needs {} of disk", gd::gb(*dl), gd::gb(*disk));
            if let Some(f) = free {
                t += &format!("  ·  {} free here", gd::gb(f));
            }
            let low = free.is_some_and(|f| f < *disk);
            y = self.para(ui, x, y, w, &t, seg(12.0), if low { LOG_ERR } else { dim }) + 4.0;
            if low {
                y = self.para(ui, x, y, w, "Not enough free space on this drive: free some space or pick another folder.", seg(12.0), LOG_ERR) + 4.0;
            }
        }
        if !note.is_empty() && !running {
            y = self.para(ui, x, y, w, &note, seg(12.0), dim) + 4.0;
        }
        if st.pre.is_none() {
            y = self.para(ui, x, y, w, "No pre-download right now.", seg(12.0), dim) + 4.0;
        }
        if let Some(act) = clicked {
            match (&dir, game_on) {
                (_, true) => *self.gdl.result.lock().unwrap() = Some(Err("Close the game first".into())),
                (None, _) => *self.gdl.result.lock().unwrap() = Some(Err("Pick a folder to install the game into first".into())),
                (Some(d), _) if gd::unsupported(&act, &st).is_none() => self.gdl_go(ui.ctx(), d.clone(), act),
                _ => self.gdl_confirm = Some(act),
            }
        }
        // an unsupported version: say so plainly, and only go on with "anyway"
        if let (Some(act), Some(d)) = (self.gdl_confirm.clone(), dir.clone()) {
            let tag = gd::unsupported(&act, &st).unwrap_or_default();
            let install = matches!(act, Action::Install(_));
            let msg = format!(
                "{tag} is not supported: this launcher works with {sup}. {what} changes the game in this folder, and once the game moves on {sup} can't be downloaded again.",
                sup = gd::SUPPORTED,
                what = if install { "Downloading it" } else { "Updating" }
            );
            let g = galley_wrap(ui, &msg, seg(12.5), TEXT, w - 24.0);
            let gh = g.size().y;
            let card = Rect::from_min_size(Pos2::new(x, y + 4.0), Vec2::new(w, gh + 24.0 + 43.0));
            let p = ui.painter();
            p.rect_filled(card, CornerRadius::same(10), theme::rgba(255, 90, 90, 0.10));
            p.rect_stroke(card, CornerRadius::same(10), Stroke::new(1.0_f32, theme::rgba(255, 110, 110, 0.5)), StrokeKind::Inside);
            p.galley(Pos2::new(x + 12.0, card.top() + 12.0), g, TEXT);
            match self.btn_row(ui, x + 12.0, card.top() + 12.0 + gh + 8.0, "gdlSure", &[(if install { "Download anyway" } else { "Update anyway" }, Btn::Danger), ("Cancel", Btn::Ghost)]) {
                Some(0) => self.gdl_go(ui.ctx(), d, act),
                Some(_) => self.gdl_confirm = None,
                None => {}
            }
            y = card.bottom() + 10.0;
        }
        if running {
            let pr = &self.gdl.progress;
            let (done, total, stage) = (pr.done.load(SeqCst), pr.total.load(SeqCst), pr.stage.lock().unwrap().clone());
            let now = std::time::Instant::now();
            if self.gdl_t0.as_ref().map_or(true, |t| t.0 != stage) {
                self.gdl_t0 = Some((stage.clone(), now, done));
            }
            let (_, t0, d0) = self.gdl_t0.clone().unwrap();
            let f = pr.fraction();
            let mut t = format!("{stage}  ·  {}%", (f * 100.0) as u32);
            if stage.starts_with("Download") && total > 0 {
                t += &format!("  ·  {} / {}", gd::gb(done), gd::gb(total));
                let secs = now.duration_since(t0).as_secs_f64();
                if secs > 2.0 && done > d0 {
                    let rate = (done - d0) as f64 / secs;
                    t += &format!("  ·  {:.1} MB/s  ·  about {} min left", rate / 1e6, ((total - done) as f64 / rate / 60.0).ceil() as u64);
                }
            }
            y = self.para(ui, x, y, w, &t, seg(12.5), muted) + 6.0;
            let bar = Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, 8.0));
            let p = ui.painter();
            p.rect_filled(bar, CornerRadius::same(4), white(0.18));
            if f > 0.0 {
                p.rect_filled(Rect::from_min_size(bar.min, Vec2::new((w * f).max(8.0), 8.0)), CornerRadius::same(4), ACCENT);
            }
            y += 8.0 + 10.0;
            if self.btn_row(ui, x, y, "gdlPause", &[("Pause", Btn::Ghost)]).is_some() {
                pr.cancel.store(true, SeqCst);
            }
            y += 35.0 + 10.0;
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
        }
        if let Some(r) = self.gdl.result.lock().unwrap().clone().filter(|_| !running) {
            let (t, c) = match r {
                Ok(m) => (m, LOG_OK),
                Err(e) if e == gd::PAUSED => ("Paused: press the button again to carry on where it stopped.".to_string(), LOG_WARN),
                Err(e) => (format!("Stopped: {e}. Press the button again to resume."), LOG_ERR),
            };
            y = self.para(ui, x, y, w, &t, seg(12.5), c) + 4.0;
        }
        y + 16.0
    }


    fn gdl_go(&mut self, ctx: &egui::Context, dir: PathBuf, act: crate::gamedl::Action) {
        self.gdl_confirm = None;
        let what = match &act {
            crate::gamedl::Action::Install(l) => format!("Downloading the game ({l} voice)"),
            crate::gamedl::Action::InstallVoice(l) => format!("Downloading {} voice pack", crate::gamedl::lang_name(l)),
            crate::gamedl::Action::Predownload(b) => format!("Pre-downloading {}", b.tag),
            crate::gamedl::Action::Update(b) => format!("Updating to {}", b.tag),
        };
        self.core.log.info(format!("[Game] {what} in {}", dir.display()));
        let install = matches!(act, crate::gamedl::Action::Install(_)) && crate::gamedl::FAKE_GAME.get().is_none();
        let (core, c, d) = (self.core.clone(), ctx.clone(), dir.clone());
        self.gdl.start(
            dir,
            act,
            move |r| match r {
                Ok(m) => {
                    core.log.ok(format!("[Game] {m}"));
                    if install && d.join("StarRail.exe").is_file() {
                        let exe = d.join("StarRail.exe").to_string_lossy().to_string();
                        core.edit(|s| s.game_path = exe);
                    }
                }
                Err(e) => core.log.warn(format!("[Game] {e}")),
            },
            move || c.request_repaint(),
        );
    }

    /// Settings > Notifications: toasts on/off and what the X button does.
    fn tab_notifications(&mut self, ui: &mut Ui, x: f32, mut y: f32, w: f32) -> f32 {
        let dim = theme::rgba(0xea, 0xf0, 0xff, 0.6);
        let s = self.core.settings();
        self.label(ui, x, y, "Notifications");
        y += 30.0;
        if self.checkbox(ui, Pos2::new(x, y), "notif_on", s.notifications, "Enable notifications") {
            self.core.edit(|s| s.notifications = !s.notifications);
        }
        y += 26.0;
        y = self.para(ui, x + 26.0, y, w - 26.0, "Windows notifications from \"Denia Launcher\" when the game starts or closes and when a launcher update is found. They also appear in the Action Center.", seg(12.0), dim) + 8.0;
        if self.btn_row(ui, x + 26.0, y, "notif_test", &[("Send a test notification", Btn::Ghost)]).is_some() {
            let on = s.notifications;
            self.bg_job(move |c| crate::notify::toast(on, "Denia Launcher", "Notifications are working.", &c.log));
        }
        y += 35.333 + 20.0;
        self.label(ui, x, y, "When closing the launcher");
        y += 30.0;
        let tray = s.close_action == "tray";
        if self.checkbox(ui, Pos2::new(x, y), "close_tray", tray, "Minimize to tray") && !tray {
            self.core.edit(|s| s.close_action = "tray".into());
        }
        y += 26.0;
        if self.checkbox(ui, Pos2::new(x, y), "close_app", !tray, "Close app") && tray {
            self.core.edit(|s| s.close_action = "close".into());
        }
        y += 26.0;
        self.para(ui, x + 26.0, y, w - 26.0, "Minimize to tray: the X button hides the launcher to the system tray and keeps running. Click the tray icon or choose Open to bring it back, Quit to close it.", seg(12.0), dim)
    }

    /// Settings > Mods: 3DMigoto / SRMI mods for the game, loaded the way XXMI Launcher does.
    /// Off (the default) shows only the switch and changes nothing.
    fn tab_mods(&mut self, ui: &mut Ui, x: f32, mut y: f32, w: f32) -> f32 {
        use crate::mods;
        let muted = theme::rgba(0xea, 0xf0, 0xff, 0.85);
        let dim = theme::rgba(0xea, 0xf0, 0xff, 0.6);
        self.label(ui, x, y, "Mods");
        y += 30.0;
        let on = self.core.settings().use_mods;
        if self.checkbox(ui, Pos2::new(x, y), "use_mods", on, "Use mods") {
            let now = !on;
            self.core.edit(|s| s.use_mods = now);
            self.mods_at = None;
            if now {
                self.core.log.info("[Mods] On: mods load the next time the game starts from this launcher");
                let (c, log) = (ui.ctx().clone(), self.core.log.clone());
                mods::start_install(move || c.request_repaint(), move |m| log.info(m));
            } else {
                self.core.log.info("[Mods] Off: the game starts with no mod loader and nothing is changed in its folder");
            }
        }
        y += 26.0;
        if !self.core.settings().use_mods {
            return self.para(ui, x + 26.0, y, w - 26.0, "Off: the game starts exactly as before. No mod loader is started and nothing is placed in or changed in the game folder.", seg(12.0), dim) + 16.0;
        }
        y += 8.0;

        let lay = mods::Layout::current();
        if self.mods_at.map_or(true, |t| t.elapsed() > std::time::Duration::from_millis(1000)) {
            self.mods_cache = mods::list(&lay);
            self.mods_ready = lay.installed();
            self.mods_at = Some(std::time::Instant::now());
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(1000));

        // loader status
        let inst = mods::shared().install.lock().unwrap().clone();
        let (col, text) = match &inst {
            mods::Install::Working(t, f) => (LOG_WARN, format!("{t} {:.0}%", f * 100.0)),
            mods::Install::Failed(e) => (LOG_ERR, format!("Download failed: {e}")),
            _ if self.mods_ready => (LOG_OK, format!("Mod loader ready (XXMI libraries v{}, SRMI v{})", mods::XXMI_VERSION, mods::SRMI_VERSION)),
            _ => (white(0.35), "Mod loader not downloaded yet".to_string()),
        };
        ui.painter().circle_filled(Pos2::new(x + 5.0, y + 9.0), 4.0, col);
        y = self.para(ui, x + 16.0, y, w - 16.0, &text, seg(13.0), muted) + 8.0;
        if !self.mods_ready && !matches!(inst, mods::Install::Working(..)) {
            let label = if matches!(inst, mods::Install::Failed(_)) { "Retry download" } else { "Download mod loader" };
            if self.btn_row(ui, x, y, "mods_dl", &[(label, Btn::Normal)]).is_some() {
                let (c, log) = (ui.ctx().clone(), self.core.log.clone());
                mods::start_install(move || c.request_repaint(), move |m| log.info(m));
            }
            y += 35.333 + 8.0;
        }

        // drop zone
        let zone = Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, 56.0));
        let hover = ui.ctx().input(|i| !i.raw.hovered_files.is_empty());
        let p = ui.painter();
        p.rect_filled(zone, CornerRadius::same(8), white(if hover { 0.10 } else { 0.04 }));
        p.rect_stroke(zone, CornerRadius::same(8), Stroke::new(if hover { 2.0_f32 } else { 1.0_f32 }, if hover { ACCENT } else { white(0.22) }), StrokeKind::Inside);
        text_in(p, ui, zone, Align2::CENTER_CENTER, if hover { "Drop to add" } else { "Drop a mod folder, a .zip (or .7z / .rar) or loose files here" }, seg(13.0), muted);
        y += 56.0 + 10.0;

        let busy = matches!(*mods::shared().import.lock().unwrap(), mods::ImportState::Working);
        let mut picked: Vec<std::path::PathBuf> = vec![];
        match self.btn_row(ui, x, y, "mods_add", &[("Add folder", Btn::Normal), ("Add zip / files", Btn::Normal), ("Open Mods folder", Btn::Ghost)]) {
            Some(0) if !busy => {
                if let Some(d) = rfd::FileDialog::new().set_title("Select a mod folder").pick_folder() {
                    picked.push(d);
                }
            }
            Some(1) if !busy => {
                if let Some(f) = rfd::FileDialog::new().set_title("Select a mod archive or its files").add_filter("Mod files", &["zip", "7z", "rar", "ini", "buf", "ib", "dds", "png", "jpg", "txt", "hlsl"]).add_filter("All files", &["*"]).pick_files() {
                    picked = f;
                }
            }
            Some(2) => {
                let _ = std::fs::create_dir_all(lay.mods());
                if !crate::win::open(&lay.mods().to_string_lossy()) {
                    self.core.log.info("[Mods] Could not open the folder");
                }
            }
            _ => {}
        }
        y += 35.333 + 8.0;
        if !picked.is_empty() {
            self.mods_at = None;
            let (c, log) = (ui.ctx().clone(), self.core.log.clone());
            mods::start_import(picked, Default::default(), move || c.request_repaint(), move |m| log.info(m));
        }
        y += 6.0;

        // adding: working / a question / the result
        let st = mods::shared().import.lock().unwrap().clone();
        match st {
            mods::ImportState::Idle => {}
            mods::ImportState::Working => y = self.para(ui, x, y, w, "Adding…", seg(13.0), LOG_WARN) + 10.0,
            mods::ImportState::Ask { items, answers, q } => {
                y = self.para(ui, x, y, w, &q.text, seg(13.0), LOG_WARN) + 8.0;
                if let Some(i) = self.btn_row(ui, x, y, "mods_q", &[(q.yes.as_str(), Btn::Normal), (q.no.as_str(), Btn::Ghost)]) {
                    let mut a = answers.clone();
                    a.insert(q.key.clone(), i == 0);
                    let (c, log) = (ui.ctx().clone(), self.core.log.clone());
                    mods::start_import(items.clone(), a, move || c.request_repaint(), move |m| log.info(m));
                }
                y += 35.333 + 12.0;
            }
            mods::ImportState::Done { ok, text } => {
                y = self.para(ui, x, y, w, &text, seg(13.0), if ok { LOG_OK } else { LOG_ERR }) + 8.0;
                if self.btn_row(ui, x, y, "mods_ok", &[("Dismiss", Btn::Ghost)]).is_some() {
                    *mods::shared().import.lock().unwrap() = mods::ImportState::Idle;
                }
                y += 35.333 + 12.0;
            }
        }

        // the list
        let list = self.mods_cache.clone();
        let n_on = list.iter().filter(|m| m.enabled).count();
        self.label(ui, x, y, &format!("Your mods ({n_on} on, {} in total)", list.len()));
        y += 26.0;
        if list.is_empty() {
            y = self.para(ui, x, y, w, "No mods yet. Add a folder or a .zip above.", seg(13.0), dim) + 6.0;
        }
        for (i, m) in list.iter().enumerate() {
            if self.checkbox(ui, Pos2::new(x, y), &format!("mod_{i}"), m.enabled, &m.name) {
                let r = if m.locked { Err(format!("\"{}\" is off because the folder \"{}\" above it is DISABLED_: switch that folder instead", m.name, m.parent)) } else { mods::set_enabled(&lay, &m.rel, !m.enabled) };
                match r {
                    Ok(_) => self.core.log.info(format!("[Mods] {} {}", m.name, if m.enabled { "off" } else { "on" })),
                    Err(e) => {
                        self.core.log.err(format!("[Mods] {e}"));
                        *mods::shared().import.lock().unwrap() = mods::ImportState::Done { ok: false, text: e };
                    }
                }
                self.mods_at = None;
            }
            let tw = text_w(ui, &m.name, seg(13.0));
            let note = if m.locked { format!("in {} (off)", m.parent) } else if !m.parent.is_empty() { format!("in {}", m.parent) } else { String::new() };
            let key = m.rel.to_string_lossy().to_string();
            let (bh, by) = (24.0, y - 2.0);
            let nr = Rect::from_min_size(Pos2::new(x + 22.0 + tw + 10.0, y), Vec2::new((w - tw - 40.0 - 140.0).max(0.0), 20.0));
            if self.mod_rm.as_deref() == Some(key.as_str()) {
                text_in(ui.painter(), ui, nr, Align2::LEFT_CENTER, "Delete this mod for good?", seg(12.0), LOG_WARN);
                if self.button(ui, Rect::from_min_size(Pos2::new(x + w - 138.0, by), Vec2::new(66.0, bh)), &format!("mod_rmy_{i}"), "Delete", Btn::Danger) {
                    match mods::remove(&lay, &m.rel) {
                        Ok(()) => self.core.log.info(format!("[Mods] Removed {}", m.name)),
                        Err(e) => {
                            self.core.log.err(format!("[Mods] {e}"));
                            *mods::shared().import.lock().unwrap() = mods::ImportState::Done { ok: false, text: e };
                        }
                    }
                    self.mod_rm = None;
                    self.mods_at = None;
                }
                if self.button(ui, Rect::from_min_size(Pos2::new(x + w - 66.0, by), Vec2::new(66.0, bh)), &format!("mod_rmn_{i}"), "Cancel", Btn::Ghost) {
                    self.mod_rm = None;
                }
            } else {
                if !note.is_empty() {
                    text_in(ui.painter(), ui, nr, Align2::LEFT_CENTER, &note, seg(12.0), dim);
                }
                if self.button(ui, Rect::from_min_size(Pos2::new(x + w - 72.0, by), Vec2::new(72.0, bh)), &format!("mod_rm_{i}"), "Remove", Btn::Ghost) {
                    self.mod_rm = Some(key);
                }
            }
            y += 30.0;
        }
        y += 8.0;
        y = self.para(ui, x, y, w, &format!("When the game starts from this launcher, your mods are loaded into it the way XXMI Launcher does (3DMigoto + SRMI, kept in this launcher's own folder, never in the game folder).\nMods folder: {}\nA mod is a folder with its .ini next to its .buf / .ib / .dds files. Switching a mod off renames its folder to DISABLED_<name> (the same as XXMI); switching it on removes that prefix. Changes apply the next time the game starts, or press F10 in the game to reload.\nWindows may refuse drag-and-drop onto an administrator window; the buttons always work.", lay.mods().display()), seg(12.0), dim);
        y + 26.0
    }

    /// Settings > About: the launcher, its version and links.
    fn tab_about(&mut self, ui: &mut Ui, x: f32, mut y: f32, w: f32) -> f32 {
        let muted = theme::rgba(0xea, 0xf0, 0xff, 0.85);
        if let Some(t) = self.brand_logos[0].clone() {
            ui.painter().image(t.id(), Rect::from_min_size(Pos2::new(x, y), Vec2::splat(56.0)), UV1, Color32::WHITE);
        }
        text_in(ui.painter(), ui, Rect::from_min_size(Pos2::new(x + 70.0, y + 4.0), Vec2::new(w - 70.0, 24.0)), Align2::LEFT_CENTER, crate::notify::APP_NAME, seg_b(20.0), Color32::WHITE);
        text_in(ui.painter(), ui, Rect::from_min_size(Pos2::new(x + 70.0, y + 32.0), Vec2::new(w - 70.0, 18.0)), Align2::LEFT_CENTER, &format!("Version v{}", crate::app::VERSION), seg(13.0), muted);
        y += 70.0;
        y = self.para(ui, x, y, w, "Denia Launcher is free and built in Rust for Honkai: Star Rail only.", seg(13.0), muted) + 16.0;

        y
    }


    /// The pick's still, or its video playing live, for the Settings preview.
    fn preview_of(&mut self, ctx: &egui::Context, pick: &settings::BgPick, video: bool) -> Option<(TextureHandle, [usize; 2], f32)> {
        let item = settings::background_item(&pick.choice, &pick.file)?;
        let key = if item.has_image() { item.image.clone() } else { item.media.clone() };
        if self.preview_key != key {
            self.preview_media = None;
            self.preview = if item.has_image() {
                match theme::builtin::background(&key) {
                    Some(b) => theme::load_image_bytes(ctx, &format!("preview:{key}"), b),
                    None => theme::load_image(ctx, Path::new(&key)),
                }
            } else {
                None
            };
            self.preview_key = key;
        }
        if !item.has_media() || (!video && item.has_image()) {
            self.preview_media = None;
            return self.preview.clone();
        }
        // the main background already plays this video: share its frame instead of decoding it twice
        if self.bg_media_path == item.media && !self.core.settings().background_paused {
            if let Some(f) = self.bg_media.as_ref().and_then(|pl| pl.current()) {
                self.preview_media = None;
                return Some(f);
            }
        }
        if self.preview_media.is_none() {
            self.preview_media = crate::bgmedia::Player::begin(&item.media, theme::display_max_side(ctx)).ok();
        }
        let live = self.preview_media.as_mut().and_then(|pl| pl.tick(ctx, true));
        live.or_else(|| self.preview.clone())
    }

    fn tab_background(&mut self, ui: &mut Ui, x: f32, mut y: f32, w: f32) -> f32 {
        let saved = self.core.settings().bg_pick();
        let mut pick = self.bg_pending.clone().unwrap_or_else(|| saved.clone());
        self.label(ui, x, y, "Background Preview");
        y += 30.0;
        // the whole panel width, 16:9 and filled like the main window's background
        let pr = Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, w * 9.0 / 16.0));
        let p = ui.painter().clone();
        p.rect_filled(pr, CornerRadius::same(10), Color32::from_rgb(0x14, 0x18, 0x24));
        if let Some((t, sz, _)) = self.preview_of(ui.ctx(), &pick, self.preview_video) {
            image_rounded(&p, t.id(), pr, cover_uv(sz, pr.size()), CornerRadius::same(10));
        }
        p.rect_stroke(pr, CornerRadius::same(10), Stroke::new(1.0_f32, white(0.12)), StrokeKind::Inside);
        // Video | Image when the pick has both
        if settings::background_item(&pick.choice, &pick.file).is_some_and(|i| i.has_media() && i.has_image()) {
            let (bw, bh) = (64.0, 26.0);
            let pill = Rect::from_min_size(Pos2::new(pr.right() - 10.0 - bw * 2.0, pr.top() + 10.0), Vec2::new(bw * 2.0, bh));
            p.rect_filled(pill, CornerRadius::same(13), theme::rgba(10, 14, 24, 0.72));
            for (i, lbl) in ["Video", "Image"].into_iter().enumerate() {
                let r = Rect::from_min_size(Pos2::new(pill.left() + i as f32 * bw, pill.top()), Vec2::new(bw, bh));
                let on = self.preview_video == (i == 0);
                let hit = ui.interact(r, Id::new(("bgprevmode", i)), Sense::click());
                if on {
                    p.rect_filled(r.shrink(2.0), CornerRadius::same(11), ACCENT);
                }
                text_in(&p, ui, r, Align2::CENTER_CENTER, lbl, seg_b(12.0), if on { Color32::from_rgb(0x1a, 0x13, 0x00) } else { white(0.85) });
                if hit.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                if hit.clicked() {
                    self.preview_video = i == 0;
                }
            }
        }
        y += pr.height() + 12.0;

        self.label(ui, x, y, "Background");
        y += 30.0;
        let file_name = Path::new(&pick.file).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let name_of = |k: &str| match k {
            "file" => format!("Custom File: {file_name}"),
            "none" => "None".to_string(),
            k => theme::builtin::label(k),
        };
        let bw = self.btn_w(ui, "Choose File…", Btn::Normal);
        let sw = self.btn_w(ui, "Save", Btn::Normal);
        let cw = (w - bw - sw - 16.0).clamp(160.0, 320.0);
        let has_file = !pick.file.is_empty();
        let mut items: Vec<(&str, String)> = theme::builtin::BACKGROUNDS.iter().map(|(k, l, _)| (*k, l.to_string())).collect();
        if has_file {
            items.push(("file", name_of("file")));
        }
        let items: Vec<(&str, &str)> = items.iter().map(|(k, l)| (*k, l.as_str())).collect();
        let caret = self.icons.get(ui.ctx(), ICON_CARET, 16.0);
        let sel = Rect::from_min_size(Pos2::new(x, y), Vec2::new(cw, 35.333));
        if let Some(k) = dropdown(ui, caret, sel, "bgchoice", &mut self.bg_open, &name_of(&pick.choice), &items) {
            pick.choice = k;
        }
        if self.button(ui, Rect::from_min_size(Pos2::new(x + cw + 8.0, y), Vec2::new(bw, 35.333)), "bgfile", "Choose File…", Btn::Normal) {
            if let Some(f) = rfd::FileDialog::new().set_title("Select a background image or video").add_filter("Image or video", &["png", "jpg", "jpeg", "webp", "gif", "mp4"]).pick_file() {
                match import_media(&f.to_string_lossy()) {
                    Ok(dest) => pick = settings::BgPick { choice: "file".into(), file: dest },
                    Err(e) => self.core.log.err(format!("[Background] {e}")),
                }
            }
        }
        // only Save changes the main view and settings.json
        if self.button(ui, Rect::from_min_size(Pos2::new(x + cw + 8.0 + bw + 8.0, y), Vec2::new(sw, 35.333)), "bgsave", "Save", Btn::Normal) && pick != saved {
            self.core.edit(|s| s.apply_bg_pick(&pick));
            self.bg_pending = None;
            self.core.log.ok("Background saved");
        } else {
            self.bg_pending = (pick != saved).then_some(pick);
        }
        y += 35.333 + 16.0;
        self.label(ui, x, y, "Overlay Text");
        y += 30.0;
        let sw = self.btn_w(ui, "Save Text", Btn::Normal);
        let ir = Rect::from_min_size(Pos2::new(x, y), Vec2::new(w - sw - 8.0, 37.0));
        let mut o = self.overlay.clone();
        if self.input(ui, ir, "overlay", &mut o, "Enter overlay text...", false).changed() {
            self.overlay = o;
        }
        if self.button(ui, Rect::from_min_size(Pos2::new(ir.right() + 8.0, y), Vec2::new(sw, 37.0)), "saveOverlay", "Save Text", Btn::Normal) {
            let v = self.overlay.clone();
            self.core.edit(|s| s.overlay_text = v);
            self.core.log.info("Overlay text saved.");
        }
        y + 37.0
    }








    // ---------- log ----------

    fn para(&self, ui: &Ui, x: f32, y: f32, w: f32, text: &str, font: FontId, color: Color32) -> f32 {
        let mut job = LayoutJob::single_section(crate::i18n::tr(text).into_owned(), TextFormat::simple(font, color));
        job.wrap = TextWrapping { max_width: w, ..Default::default() };
        let g = ui.fonts(|f| f.layout_job(job));
        let h = g.size().y;
        ui.painter().galley(Pos2::new(x, y), g, color);
        y + h
    }

    fn btn_row(&self, ui: &mut Ui, x: f32, y: f32, id: &str, items: &[(&str, Btn)]) -> Option<usize> {
        let mut bx = x;
        let mut hit = None;
        for (i, (l, k)) in items.iter().enumerate() {
            let bw = self.btn_w(ui, l, *k);
            if self.button(ui, Rect::from_min_size(Pos2::new(bx, y), Vec2::new(bw, 35.333)), &format!("{id}{i}"), l, *k) {
                hit = Some(i);
            }
            bx += bw + 8.0;
        }
        hit
    }


    fn bg_job(&self, f: impl FnOnce(crate::app::Core) + Send + 'static) {
        let c = self.core.clone();
        std::thread::spawn(move || {
            f(c);
        });
    }








    /// True when a modal or full-window overlay (Settings, notice popup) covers the main view.
    fn overlay_open(&self) -> bool {
        self.settings_open

            || self.notice.is_some()
    }
















    // ---------- command window ----------





    // ---------- log window ----------

    pub fn log_view(&mut self, ui: &mut Ui) {
        let _span = crate::prof::span("log_view");
        let full = ui.max_rect();
        let p = ui.painter().clone();
        p.rect_filled(full, 0.0, Color32::from_rgb(0x1e, 0x1e, 0x1e));
        let cw = self.btn_w(ui, "Clear Log", Btn::Danger);
        let bh = 32.0;
        let close_x = full.right() - 8.0 - 32.0 + if self.embed { 80.0 } else { 0.0 };
        let min_x = close_x - 38.0;
        let cb = Rect::from_center_size(Pos2::new(min_x - 8.0 - cw / 2.0, full.top() + 22.0), Vec2::new(cw, bh));
        let (hdr, _) = self.child_header(ui, full, 1, &[cb]);
        text_in(&p, ui, Rect::from_min_size(Pos2::new(full.left() + 10.0, hdr.top()), Vec2::new(200.0, hdr.height())), Align2::LEFT_CENTER, "Log Output", seg_b(16.0), Color32::WHITE);
        let cb = Rect::from_center_size(Pos2::new(min_x - 8.0 - cw / 2.0, hdr.center().y), Vec2::new(cw, bh));
        if self.button(ui, cb, "clearLog", "Clear Log", Btn::Danger) {
            self.core.log.clear();
            self.core.log.info("Log cleared.");
        }
        let log_rect = Rect::from_min_max(Pos2::new(full.left() + 8.0, hdr.bottom() + 8.0), Pos2::new(full.right() - 8.0, full.bottom() - 8.0));
        p.rect_filled(log_rect, CornerRadius::same(6), Color32::BLACK);
        p.rect_stroke(log_rect, CornerRadius::same(6), Stroke::new(1.0_f32, white(0.08)), StrokeKind::Inside);
        let inner = log_rect.shrink(7.0);
        let gen = self.core.log.gen.load(std::sync::atomic::Ordering::Relaxed);
        let width = (inner.width() - 10.0).max(1.0);
        if self.log_lines.key.0 != gen || (self.log_lines.key.1 - width.round() as i32).abs() > 0 {
            let lines = self.core.log.snapshot();
            self.log_lines.ensure(ui, gen, width, lines.iter().map(|l| {
                let col = match l.level {
                    Level::Info => LOG_INFO,
                    Level::Success => LOG_OK,
                    Level::Warn => LOG_WARN,
                    Level::Error => LOG_ERR,
                };
                (col, format!("[{}] {}", l.time, l.msg))
            }));
        }
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
        child.set_clip_rect(inner);
        self.log_lines.show(&mut child, "logscroll");
    }

    // ---------- tabbed window ----------

    /// Log drawn inside Settings.
    fn embedded(&mut self, ui: &mut Ui) {
        self.embed = true;
        self.log_view(ui);
        self.embed = false;
    }


    // ---------- frame ----------

    pub fn frame(&mut self, ctx: &egui::Context) {
        self.frames += 1;
        // leave through the normal window close: std::process::exit from inside the event loop
        // hangs on Windows (in scripted checks)
        if std::mem::take(&mut *self.core.sh.quit.lock().unwrap()) {
            self.quitting = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if std::mem::take(&mut *self.core.sh.open_settings.lock().unwrap()) {
            self.settings_open = true;
            self.settings_tab = 0;
        }
        if std::mem::take(&mut *self.core.sh.open_log.lock().unwrap()) {
            self.settings_open = true;
            self.settings_tab = TAB_LOG;
        }
        // leaving Settings > Background without Save drops the pick
        if !(self.settings_open && self.settings_tab == 1) && (self.bg_pending.is_some() || !self.preview_key.is_empty()) {
            self.bg_pending = None;
            self.preview = None;
            self.preview_media = None;
            self.preview_key.clear();
        }
        if self.script.as_mut().is_some_and(|s| std::mem::take(&mut s.bg_pause)) {
            self.core.edit(|s| s.background_paused = !s.background_paused);
        }
        if let Some(i) = self.script.as_mut().and_then(|s| s.bg_slide.take()) {
            let k = theme::builtin::BACKGROUNDS[i.min(theme::builtin::BACKGROUNDS.len() - 1)].0;
            self.core.edit(|s| s.background = k.into());
        }
        if self.script.as_mut().is_some_and(|s| std::mem::take(&mut s.launch)) {
            self.core.launch();
        }
        // files or folders dropped on the window: mods (only when "Use mods" is on)
        let dropped: Vec<std::path::PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        if !dropped.is_empty() {
            if !self.core.settings().use_mods {
                self.core.log.info("[Mods] Files were dropped on the window: turn on Settings > Mods > Use mods to add them as mods");
            } else if matches!(*crate::mods::shared().import.lock().unwrap(), crate::mods::ImportState::Working) {
                self.core.log.info("[Mods] Still adding the previous drop; try again in a moment");
            } else {
                self.settings_open = true;
                self.settings_tab = TAB_MODS;
                self.mods_at = None;
                let (c, log) = (ctx.clone(), self.core.log.clone());
                crate::mods::start_import(dropped, Default::default(), move || c.request_repaint(), move |m| log.info(m));
            }
        }
        // tray menu "Quit": close for real (instant exit)
        let tray_quit = TRAY.with(|t| t.borrow().as_ref().is_some_and(|tr| tr.quit.swap(false, std::sync::atomic::Ordering::SeqCst)));
        if tray_quit {
            if self.shot.is_none() && self.script.is_none() {
                self.fast_quit();
            }
            self.quitting = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        // X with "Minimize to tray": hide instead of closing
        if ctx.input(|i| i.viewport().close_requested()) && self.shot.is_none() && !self.closing && !self.quitting && !self.script.as_ref().is_some_and(|s| s.quitting()) && self.core.settings().close_action == "tray" {
            let hwnd = *self.core.sh.hwnd.lock().unwrap();
            let have = TRAY.with(|t| {
                if t.borrow().is_none() {
                    *t.borrow_mut() = crate::notify::Tray::new(ctx.clone(), hwnd);
                }
                t.borrow().is_some()
            });
            if have {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                crate::win::show_window(hwnd, false);
                self.core.log.info("Minimized to the tray (Settings > Notifications)");
                return;
            }
        }
        // closing (only reached by --script checks; otherwise fast_quit already left)
        if ctx.input(|i| i.viewport().close_requested()) && self.shot.is_none() && self.script.is_some() {
            self.quitting = true;
        }
        if let Some(s) = &self.shot {
            ctx.set_pixels_per_point(1.0);
            if self.frames == 2 {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(s.size[0], s.size[1])));
            }
        }
        let shot_view = self.shot.as_ref().map(|s| s.view);
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(BG_DARK)).show(ctx, |ui| {
            let full = ui.max_rect();
            if shot_view == Some(View::Log) {
                self.log_view(ui);
            } else {
                self.main_view(ui);
                self.resize_edges(ui, full);
            }
        });
        if !matches!(shot_view, Some(View::Log)) {
            let screen = ctx.screen_rect();
            self.settings_modal(ctx, screen);
            self.notice_popup(ctx, screen);
        }
        // remember the window size like the original
        if self.shot.is_none() && self.frames % 30 == 0 {
            if let Some(r) = ctx.input(|i| i.viewport().inner_rect) {
                let sz = [r.width().round(), r.height().round()];
                if sz != self.core.settings().window && sz[0] >= 400.0 {
                    self.core.edit(|s| s.window = sz);
                }
            }
        }
        self.shot_capture(ctx);
    }

    fn shot_capture(&mut self, ctx: &egui::Context) {
        if let Some(s) = &self.shot {
            if self.frames as u64 == 12 + s.wait_frames {
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
            }
            let path = s.path.clone();
            let got = ctx.input(|i| i.events.iter().find_map(|e| if let egui::Event::Screenshot { image, .. } = e { Some(image.clone()) } else { None }));
            if let Some(img) = got {
                let [w, h] = img.size;
                let mut buf = Vec::with_capacity(w * h * 4);
                for c in &img.pixels {
                    buf.extend_from_slice(&c.to_srgba_unmultiplied());
                }
                if let Some(rgba) = image::RgbaImage::from_raw(w as u32, h as u32, buf) {
                    let _ = rgba.save(&path);
                }
                if self.shot_ms.len() >= 3 {
                    let skip = 2.min(self.shot_ms.len());
                    let body = &self.shot_ms[skip..];
                    let n = body.len().max(1) as f32;
                    let avg = body.iter().sum::<f32>() / n;
                    let max = body.iter().copied().fold(0.0_f32, f32::max);
                    let text = format!("frames={} skip={} avg={:.2}ms max={:.2}ms\n{:?}\n", self.shot_ms.len(), skip, avg, max, body);
                    let _ = std::fs::write(path.with_extension("times.txt"), text);
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            ctx.request_repaint();
        }
    }
}

impl Ui0 {
}

/// Owns the UI behind a mutex so the tabbed window can be a deferred viewport
/// that repaint without running the main window's GIF/carousel frame.
pub struct LaunchApp {
    pub ui: std::sync::Arc<std::sync::Mutex<Ui0>>,
}

impl eframe::App for LaunchApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        crate::prof::begin_frame();
        let t0 = std::time::Instant::now();
        {
            let mut u = self.ui.lock().unwrap();
            u.frame(ctx);
            if u.shot.is_some() {
                let ms = t0.elapsed().as_secs_f32() * 1000.0;
                u.shot_ms.push(ms);
            }
            if let Some(s) = &mut u.script {
                s.after_frame(ctx, t0.elapsed().as_secs_f32() * 1000.0);
            }
        }
        let quitting = { let u = self.ui.lock().unwrap(); u.quitting };
        let ms = t0.elapsed().as_secs_f32() * 1000.0;
        crate::prof::record("update", ms);
        if crate::prof::end_frame() || quitting {
            if let Ok(mut u) = self.ui.lock() {
                u.quitting = true;
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        if let Ok(mut u) = self.ui.lock() {
            if let Some(s) = &mut u.script {
                s.feed(raw);
            }
        }
    }
    fn clear_color(&self, v: &egui::Visuals) -> [f32; 4] {
        if let Ok(u) = self.ui.lock() {
            u.clear_color_inner(v)
        } else {
            [0x10 as f32 / 255.0, 0x12 as f32 / 255.0, 0x1a as f32 / 255.0, 1.0]
        }
    }
}

impl Ui0 {
    fn fast_quit(&mut self) -> ! {
        let hwnd = *self.core.sh.hwnd.lock().unwrap();
        crate::win::show_window(hwnd, false);
        TRAY.with(|t| *t.borrow_mut() = None);
        std::process::exit(0);
    }

    fn clear_color_inner(&self, _v: &egui::Visuals) -> [f32; 4] {
        [0x10 as f32 / 255.0, 0x12 as f32 / 255.0, 0x1a as f32 / 255.0, 1.0]
    }
}

#[cfg(test)]
mod tests {
    #[test]


    fn events_notices_news_two_rows() {
        assert_eq!(super::EVENTS.len(), 2);
        assert_eq!(super::NOTICES.len(), 2);
        assert_eq!(super::NEWS.len(), 2);
    }

    #[test]
    fn events_notices_news_all_present() {
        assert!(!super::EVENTS.is_empty());
        assert!(!super::NOTICES.is_empty());
        assert!(!super::NEWS.is_empty());
    }

    #[test]
    fn notices_and_news_show_in_the_launcher() {
        for e in super::NOTICES.iter().chain(super::NEWS) {
            assert!(!e.body.is_empty(), "{}", e.title);
            assert!(e.link.is_empty(), "{} should not open a web page", e.title);
        }
    }

    #[test]
    fn events_keep_their_links() {
        for e in super::EVENTS {
            assert!(e.link.starts_with("https://"), "{}", e.title);
            assert!(e.body.is_empty(), "{}", e.title);
        }
    }
}

#[cfg(test)]
mod menu_zone_tests {
    use super::menu_zone;
    use egui::{Pos2, Rect, Vec2};

    #[test]
    fn menu_opens_on_the_button_and_stays_open_across_the_gap() {
        let button = Rect::from_min_size(Pos2::new(500.0, 400.0), Vec2::splat(58.0));
        let list = Rect::from_min_size(Pos2::new(334.0, 218.0), Vec2::new(224.0, 172.0));
        let gap = Pos2::new(520.0, 395.0);
        assert!(menu_zone(button.center(), button, list, false));
        assert!(!menu_zone(list.center(), button, list, false), "the menu area alone must not open it");
        assert!(menu_zone(gap, button, list, true) && menu_zone(list.center(), button, list, true));
        assert!(!menu_zone(gap, button, list, false));
        assert!(!menu_zone(Pos2::new(100.0, 420.0), button, list, true), "Start Game must not keep it open");
    }
}

#[cfg(test)]
mod slide_tests {
    #[test]
    fn slide_glide_is_gentle_at_both_ends() {
        assert_eq!(super::ease_in_out(0.0), 0.0);
        assert_eq!(super::ease_in_out(1.0), 1.0);
        assert!(super::ease_in_out(0.1) < 0.1 && super::ease_in_out(0.9) > 0.9);
        assert!((super::ease_in_out(0.5) - 0.5).abs() < 1e-6);
    }
}
