//! Custom Denia / HoYoPlay-style installer UI (dark theme, pink accent, expandable Customize, smooth progress bar).

use crate::install::{self, InstallOptions, Progress, UninstallSummary};
use egui::{
    Align2, Color32, CornerRadius, CursorIcon, FontData, FontDefinitions, FontFamily, FontId, Id, Pos2, Rect, Sense,
    Stroke, StrokeKind, TextureHandle, Ui, Vec2,
};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

pub const BG_DARK: Color32 = Color32::from_rgb(0x0b, 0x0f, 0x1a);
pub const PANEL_DARK: Color32 = Color32::from_rgb(0x16, 0x1b, 0x2a);
pub const TILE_DARK: Color32 = Color32::from_rgb(0x22, 0x26, 0x38);
pub const ACCENT: Color32 = Color32::from_rgb(0xf3, 0xaf, 0xd3);
pub const ACCENT_HOVER: Color32 = Color32::from_rgb(0xf8, 0xc4, 0xe0);
pub const TEXT: Color32 = Color32::from_rgb(0xea, 0xf0, 0xff);
pub const MUTED: Color32 = Color32::from_rgb(0x9b, 0xa8, 0xc7);
pub const OK_GREEN: Color32 = Color32::from_rgb(0x4d, 0xff, 0x88);
pub const DANGER: Color32 = Color32::from_rgb(0xe5, 0x39, 0x35);
pub const DANGER_HOVER: Color32 = Color32::from_rgb(0xf0, 0x50, 0x4c);

const BG_BYTES: &[u8] = include_bytes!("../../launcher/assets/bg-denia-banner.jpg");
// 128x128 Denia badge converted from denia-launcher.ico at build time (no PNG decoding at startup).
const LOGO_RGBA: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/badge_128.rgba"));

const UV1: Rect = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));

fn rgba(r: u8, g: u8, b: u8, a: f32) -> Color32 {
    let a = a.clamp(0.0, 1.0);
    let m = |c: u8| (c as f32 * a).round() as u8;
    Color32::from_rgba_premultiplied(m(r), m(g), m(b), (a * 255.0).round() as u8)
}

fn white(a: f32) -> Color32 {
    rgba(255, 255, 255, a)
}

fn seg(px: f32) -> FontId {
    FontId::new(px, FontFamily::Proportional)
}

pub fn install_fonts(ctx: &egui::Context) {
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
    let mut defs = FontDefinitions::default();
    if let Ok(bytes) = std::fs::read(format!(r"{windir}\Fonts\segoeui.ttf")) {
        defs.font_data.insert("segoe".into(), Arc::new(FontData::from_owned(bytes)));
        defs.families.entry(FontFamily::Proportional).or_default().insert(0, "segoe".into());
    }
    ctx.set_fonts(defs);
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = BG_DARK;
    visuals.panel_fill = BG_DARK;
    visuals.override_text_color = Some(TEXT);
    visuals.selection.bg_fill = rgba(243, 175, 211, 0.30);
    ctx.set_visuals(visuals);
}

fn load_texture(ctx: &egui::Context, name: &str, bytes: &[u8]) -> Option<(TextureHandle, [usize; 2])> {
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let sz = [img.width() as usize, img.height() as usize];
    let color = egui::ColorImage::from_rgba_unmultiplied(sz, img.as_raw());
    Some((ctx.load_texture(name, color, egui::TextureOptions::LINEAR), sz))
}

fn cover_uv(img: [usize; 2], dst: Vec2) -> Rect {
    let ir = img[0] as f32 / img[1].max(1) as f32;
    let dr = dst.x / dst.y.max(1.0);
    if ir > dr {
        let keep = dr / ir;
        let pad = (1.0 - keep) * 0.5;
        Rect::from_min_max(Pos2::new(pad, 0.0), Pos2::new(1.0 - pad, 1.0))
    } else {
        let keep = ir / dr;
        let pad = (1.0 - keep) * 0.5;
        Rect::from_min_max(Pos2::new(0.0, pad), Pos2::new(1.0, 1.0 - pad))
    }
}

#[derive(Clone, Debug)]
enum Phase {
    Ready,
    Installing(Progress),
    Installed { exe: PathBuf, version: String },
    Error(String),
    AlreadyInstalled(PathBuf),
    UninstallReady(PathBuf),
    Uninstalling,
    Uninstalled(UninstallSummary),
}

pub struct SetupApp {
    phase: Arc<Mutex<Phase>>,
    install_dir: String,
    desktop_shortcut: bool,
    start_menu_shortcut: bool,
    customize_open: bool,
    bg: Option<(TextureHandle, [usize; 2])>,
    logo: Option<(TextureHandle, [usize; 2])>,
    last_height: f32,
    /// Elevated continuation (--go): run the install/uninstall on the first frame.
    auto_go: bool,
    /// "Also Clear User Data" on the uninstall dialog.
    clear_user_data: bool,
    /// Came from the "Already installed" screen: Cancel goes back there instead of closing.
    from_already: bool,
    uninst_started: Option<std::time::Instant>,
    self_delete_scheduled: bool,
}

impl SetupApp {
    pub fn new(ctx: &egui::Context, args: crate::Args) -> Self {
        install_fonts(ctx);
        let crate::Args { uninstall, dir: custom_dir, desktop, start_menu, go, clear_user_data, .. } = args;
        let default_dir = custom_dir
            .or_else(|| install::read_installed_dir(install::UNINSTALL_REG_SUBKEY))
            .unwrap_or_else(install::default_install_dir);
        let existing = if uninstall || go { None } else { install::existing_install() };
        let initial_phase = if uninstall {
            Phase::UninstallReady(default_dir.clone())
        } else if let Some(dir) = &existing {
            Phase::AlreadyInstalled(dir.clone())
        } else {
            Phase::Ready
        };
        Self {
            phase: Arc::new(Mutex::new(initial_phase)),
            install_dir: default_dir.to_string_lossy().to_string(),
            desktop_shortcut: desktop,
            start_menu_shortcut: start_menu,
            customize_open: false,
            bg: load_texture(ctx, "setup_bg", BG_BYTES),
            logo: Some((
                ctx.load_texture("setup_logo", egui::ColorImage::from_rgba_unmultiplied([128, 128], LOGO_RGBA), egui::TextureOptions::LINEAR),
                [128, 128],
            )),
            last_height: 410.0,
            auto_go: go,
            clear_user_data,
            from_already: false,
            self_delete_scheduled: false,
            uninst_started: None,
        }
    }

    /// Asks Windows for administrator rights and continues in the elevated copy; true if this window should close.
    fn elevate(ctx: &egui::Context, params: &str) -> bool {
        match install::relaunch_elevated(params) {
            Ok(true) => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                true
            }
            Ok(false) => false,
            Err(e) => {
                eprintln!("elevation failed: {e}");
                false
            }
        }
    }

    fn start_install(&self, ctx: egui::Context) {
        let dir = PathBuf::from(self.install_dir.trim());
        if self.install_dir.trim().is_empty() {
            *self.phase.lock().unwrap() = Phase::Error("Please choose a valid install folder.".into());
            return;
        }
        *self.phase.lock().unwrap() = Phase::Installing(Progress {
            frac: 0.02,
            got: 0,
            total: 0,
            status: "Starting installation...".into(),
        });
        ctx.request_repaint();
        if install::dir_needs_admin(&dir) {
            let params = format!(
                "--go --dir {} --desktop {} --startmenu {}",
                install::quote_arg(&dir.to_string_lossy()),
                u8::from(self.desktop_shortcut),
                u8::from(self.start_menu_shortcut)
            );
            if Self::elevate(&ctx, &params) {
                return;
            }
            *self.phase.lock().unwrap() =
                Phase::Error("Administrator permission is needed to install to this folder. Allow it, or choose another folder in Customize.".into());
            return;
        }
        let opts = InstallOptions {
            dir,
            desktop_shortcut: self.desktop_shortcut,
            start_menu_shortcut: self.start_menu_shortcut,
        };
        let phase = self.phase.clone();
        *phase.lock().unwrap() = Phase::Installing(Progress {
            frac: 0.02,
            got: 0,
            total: 0,
            status: "Starting installation...".into(),
        });
        ctx.request_repaint();

        std::thread::spawn(move || {
            let phase_cb = phase.clone();
            let ctx_cb = ctx.clone();
            let res = install::run_install(&opts, &move |p| {
                *phase_cb.lock().unwrap() = Phase::Installing(p);
                ctx_cb.request_repaint();
            });
            match res {
                Ok((exe, version)) => *phase.lock().unwrap() = Phase::Installed { exe, version },
                Err(e) => *phase.lock().unwrap() = Phase::Error(e),
            }
            ctx.request_repaint();
        });
    }

    fn start_uninstall(&mut self, dir: PathBuf, ctx: egui::Context) {
        if install::uninstall_needs_admin(&dir) {
            let params = format!(
                "--go --uninstall --dir {} --clear {}",
                install::quote_arg(&dir.to_string_lossy()),
                u8::from(self.clear_user_data)
            );
            if Self::elevate(&ctx, &params) {
                return;
            }
            *self.phase.lock().unwrap() = Phase::Error("Administrator permission is needed to uninstall from this folder.".into());
            return;
        }
        let phase = self.phase.clone();
        *phase.lock().unwrap() = Phase::Uninstalling;
        self.uninst_started = Some(std::time::Instant::now());
        let clear = self.clear_user_data;
        ctx.request_repaint();
        std::thread::spawn(move || {
            let res = install::run_uninstall(&dir, clear);
            // Keep the progress state visible for a moment.
            std::thread::sleep(std::time::Duration::from_millis(900));
            match res {
                Ok(summary) => *phase.lock().unwrap() = Phase::Uninstalled(summary),
                Err(e) => *phase.lock().unwrap() = Phase::Error(e),
            }
            ctx.request_repaint();
        });
    }

    /// Frameless like the launcher's main window: no bar and no title, just floating min/close
    /// buttons on the art, with an invisible drag strip along the top.
    fn draw_titlebar(&self, ui: &mut Ui, full: Rect) {
        let bar = Rect::from_min_size(full.min, Vec2::new(full.width(), 36.0));
        let drag = ui.interact(
            Rect::from_min_max(bar.min, Pos2::new(bar.right() - 80.0, bar.bottom())),
            Id::new("setup_drag"),
            Sense::drag(),
        );
        if drag.drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }

        let cy = bar.center().y;
        let btn = |x: f32| Rect::from_min_size(Pos2::new(x, cy - 14.0), Vec2::new(32.0, 28.0));
        let close_x = bar.right() - 8.0 - 32.0;
        let close_r = btn(close_x);
        let min_r = btn(close_x - 38.0);
        let p = ui.painter();

        let min_resp = ui.interact(min_r, Id::new("setup_min"), Sense::click());
        if min_resp.hovered() {
            p.rect_filled(min_r, CornerRadius::same(7), rgba(0, 0, 0, 0.3));
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let m = min_r.center();
        p.line_segment([m + Vec2::new(-5.0, 1.0), m + Vec2::new(5.0, 1.0)], Stroke::new(1.5_f32, rgba(0, 0, 0, 0.35)));
        p.line_segment([m - Vec2::new(5.0, 0.0), m + Vec2::new(5.0, 0.0)], Stroke::new(1.5_f32, Color32::WHITE));
        if min_resp.clicked() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }

        let close_resp = ui.interact(close_r, Id::new("setup_close"), Sense::click());
        if close_resp.hovered() {
            p.rect_filled(close_r, CornerRadius::same(7), rgba(0, 0, 0, 0.3));
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let c = close_r.center();
        let d = Vec2::new(0.0, 1.0);
        p.line_segment([c + d + Vec2::new(-5.0, -5.0), c + d + Vec2::new(5.0, 5.0)], Stroke::new(1.6_f32, rgba(0, 0, 0, 0.35)));
        p.line_segment([c + d + Vec2::new(5.0, -5.0), c + d + Vec2::new(-5.0, 5.0)], Stroke::new(1.6_f32, rgba(0, 0, 0, 0.35)));
        p.line_segment([c + Vec2::new(-5.0, -5.0), c + Vec2::new(5.0, 5.0)], Stroke::new(1.6_f32, Color32::WHITE));
        p.line_segment([c + Vec2::new(5.0, -5.0), c + Vec2::new(-5.0, 5.0)], Stroke::new(1.6_f32, Color32::WHITE));
        if close_resp.clicked() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn draw_hero(&self, ui: &mut Ui, full: Rect, uninstall: bool) {
        let p = ui.painter();
        let side = 88.0;
        let tile = Rect::from_center_size(Pos2::new(full.center().x, full.top() + 104.0), Vec2::splat(side));
        let cr = CornerRadius::same(20);
        p.rect_filled(tile, cr, TILE_DARK);
        p.rect_stroke(tile, cr, Stroke::new(2.0, rgba(243, 175, 211, 0.85)), StrokeKind::Inside);
        if let Some((tex, sz)) = &self.logo {
            let inner = tile.shrink(6.0);
            let k = (inner.width() / sz[0] as f32).min(inner.height() / sz[1] as f32);
            p.image(
                tex.id(),
                Rect::from_center_size(inner.center(), Vec2::new(sz[0] as f32 * k, sz[1] as f32 * k)),
                UV1,
                Color32::WHITE,
            );
        }
        p.text(
            Pos2::new(full.center().x, tile.bottom() + 26.0),
            Align2::CENTER_CENTER,
            "Denia Launcher",
            seg(24.0),
            TEXT,
        );
        p.text(
            Pos2::new(full.center().x, tile.bottom() + 50.0),
            Align2::CENTER_CENTER,
            if uninstall {
                format!("Uninstall Denia Launcher · v{}", install::VERSION)
            } else {
                format!("v{}", install::VERSION)
            },
            seg(13.0),
            MUTED,
        );
    }

    fn primary_button(&self, ui: &mut Ui, rect: Rect, id: &str, label: &str, fill: Color32, hover: Color32, fg: Color32) -> bool {
        let resp = ui.interact(rect, Id::new(id), Sense::click());
        let bg = if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            hover
        } else {
            fill
        };
        let cr = CornerRadius::same((rect.height() * 0.5) as u8);
        ui.painter().rect_filled(rect, cr, bg);
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, label, seg(16.0), fg);
        resp.clicked()
    }

    /// Subtle text link in the "Customize >" style.
    fn text_link(ui: &mut Ui, rect: Rect, id: &str, label: &str) -> bool {
        let resp = ui.interact(rect, Id::new(id), Sense::click());
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let fg = if resp.hovered() { ACCENT } else { MUTED };
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, label, seg(13.5), fg);
        resp.clicked()
    }

    fn secondary_button(&self, ui: &mut Ui, rect: Rect, id: &str, label: &str) -> bool {
        let resp = ui.interact(rect, Id::new(id), Sense::click());
        let bg = if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            white(0.16)
        } else {
            white(0.08)
        };
        let cr = CornerRadius::same(8);
        ui.painter().rect_filled(rect, cr, bg);
        ui.painter().rect_stroke(rect, cr, Stroke::new(1.0, white(0.18)), StrokeKind::Inside);
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, label, seg(13.0), TEXT);
        resp.clicked()
    }

    fn draw_checkbox(ui: &mut Ui, checked: &mut bool, label: &str) {
        let row_h = 24.0;
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), row_h), Sense::click());
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if resp.clicked() {
            *checked = !*checked;
        }
        let p = ui.painter();
        let box_r = Rect::from_min_size(Pos2::new(rect.left(), rect.center().y - 9.0), Vec2::splat(18.0));
        let cr = CornerRadius::same(5);
        if *checked {
            let fill = if resp.hovered() { ACCENT_HOVER } else { ACCENT };
            p.rect_filled(box_r, cr, fill);
            let c = box_r.center();
            p.line_segment([c + Vec2::new(-4.5, 0.2), c + Vec2::new(-1.2, 3.5)], Stroke::new(2.0_f32, BG_DARK));
            p.line_segment([c + Vec2::new(-1.2, 3.5), c + Vec2::new(4.8, -3.2)], Stroke::new(2.0_f32, BG_DARK));
        } else {
            let fill = if resp.hovered() { rgba(28, 34, 52, 0.95) } else { rgba(11, 15, 26, 0.85) };
            let border = if resp.hovered() { rgba(243, 175, 211, 0.65) } else { white(0.24) };
            p.rect_filled(box_r, cr, fill);
            p.rect_stroke(box_r, cr, Stroke::new(1.2_f32, border), StrokeKind::Inside);
        }
        p.text(
            Pos2::new(box_r.right() + 10.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            seg(13.0),
            if resp.hovered() { Color32::WHITE } else { TEXT },
        );
    }

    fn draw_progress_bar(&self, ui: &mut Ui, bar: Rect, frac: f32) {
        let p = ui.painter();
        let f = frac.clamp(0.0, 1.0);
        p.rect_filled(bar, CornerRadius::same(4), white(0.24));
        if f > 0.0 {
            let fill = Rect::from_min_size(bar.min, Vec2::new((bar.width() * f).max(8.0), bar.height()));
            p.rect_filled(fill, CornerRadius::same(4), ACCENT);
            let glow = Rect::from_min_max(
                Pos2::new((fill.right() - 24.0).max(fill.left()), fill.top()),
                fill.max,
            );
            p.rect_filled(glow, CornerRadius::same(4), Color32::from_rgb(0xfb, 0xe0, 0xee));
        }
    }
}

impl eframe::App for SetupApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.auto_go {
            self.auto_go = false;
            let start_phase = self.phase.lock().unwrap().clone();
            match start_phase {
                Phase::Ready => self.start_install(ctx.clone()),
                Phase::UninstallReady(dir) => self.start_uninstall(dir, ctx.clone()),
                _ => {}
            }
        }
        let phase = self.phase.lock().unwrap().clone();
        // Start the retrying self-delete as soon as uninstall finishes, so uninstall.exe also disappears
        // when the window is closed with X instead of Finish.
        if let Phase::Uninstalled(sum) = &phase {
            if !self.self_delete_scheduled {
                self.self_delete_scheduled = true;
                if let Some(p) = &sum.self_delete {
                    install::schedule_self_delete(p, self.clear_user_data && !install::looks_like_game_folder(&sum.dir));
                }
            }
        }
        let uninst_ui = matches!(phase, Phase::UninstallReady(_) | Phase::Uninstalling | Phase::Uninstalled(_));
        let want = if matches!(phase, Phase::Ready) && self.customize_open {
            Vec2::new(640.0, 520.0)
        } else {
            Vec2::new(640.0, 410.0)
        };
        if (want.y - self.last_height).abs() > 1.0 {
            self.last_height = want.y;
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(want));
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(BG_DARK))
            .show(ctx, |ui| {
                let full = ui.max_rect();
                let p = ui.painter();
                p.rect_filled(full, 0.0, BG_DARK);
                if let Some((tex, sz)) = &self.bg {
                    p.image(tex.id(), full, cover_uv(*sz, full.size()), Color32::WHITE);
                }
                p.rect_filled(full, 0.0, rgba(11, 15, 26, 0.78));
                p.rect_stroke(full, 0.0, Stroke::new(1.0, white(0.10)), StrokeKind::Inside);

                self.draw_titlebar(ui, full);
                self.draw_hero(ui, full, uninst_ui);

                match phase {
                    Phase::AlreadyInstalled(dir) => {
                        ui.painter().text(
                            Pos2::new(full.center().x, 226.0),
                            Align2::CENTER_CENTER,
                            format!("Already installed at {}", dir.display()),
                            seg(13.0),
                            MUTED,
                        );
                        let btn = Rect::from_center_size(Pos2::new(full.center().x, 270.0), Vec2::new(260.0, 48.0));
                        if self.primary_button(ui, btn, "already_launch", "Launch Now", ACCENT, ACCENT_HOVER, BG_DARK) {
                            if let Err(e) = install::launch_installed(&dir.join(install::ASSET)) {
                                *self.phase.lock().unwrap() = Phase::Error(e);
                            } else {
                                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                        }
                        let re_r = Rect::from_center_size(Pos2::new(full.center().x - 52.0, 322.0), Vec2::new(80.0, 28.0));
                        let un_r = Rect::from_center_size(Pos2::new(full.center().x + 52.0, 322.0), Vec2::new(80.0, 28.0));
                        if Self::text_link(ui, re_r, "already_reinstall", "Reinstall") {
                            self.install_dir = dir.to_string_lossy().to_string();
                            *self.phase.lock().unwrap() = Phase::Ready;
                        }
                        if Self::text_link(ui, un_r, "already_uninstall", "Uninstall") {
                            self.from_already = true;
                            *self.phase.lock().unwrap() = Phase::UninstallReady(dir);
                        }
                        ui.painter().text(Pos2::new(full.center().x, 322.0), Align2::CENTER_CENTER, "·", seg(13.5), MUTED);
                    }

                    Phase::Ready => {
                        let btn = Rect::from_center_size(Pos2::new(full.center().x, 258.0), Vec2::new(260.0, 48.0));
                        if self.primary_button(ui, btn, "install_now", "Install Now", ACCENT, ACCENT_HOVER, BG_DARK) {
                            self.start_install(ctx.clone());
                        }

                        let cust_r = Rect::from_center_size(Pos2::new(full.center().x, 314.0), Vec2::new(130.0, 28.0));
                        let cust_resp = ui.interact(cust_r, Id::new("cust_toggle"), Sense::click());
                        if cust_resp.hovered() {
                            ctx.set_cursor_icon(CursorIcon::PointingHand);
                        }
                        let cust_fg = if cust_resp.hovered() { ACCENT } else { MUTED };
                        let p = ui.painter();
                        p.text(
                            Pos2::new(cust_r.center().x - 7.0, cust_r.center().y),
                            Align2::CENTER_CENTER,
                            "Customize",
                            seg(13.5),
                            cust_fg,
                        );
                        let chev = Pos2::new(cust_r.center().x + 34.0, cust_r.center().y + 0.5);
                        let chev_stroke = Stroke::new(1.6_f32, cust_fg);
                        if self.customize_open {
                            p.line_segment([chev + Vec2::new(-4.0, -2.0), chev + Vec2::new(0.0, 2.5)], chev_stroke);
                            p.line_segment([chev + Vec2::new(0.0, 2.5), chev + Vec2::new(4.0, -2.0)], chev_stroke);
                        } else {
                            p.line_segment([chev + Vec2::new(-2.0, -4.0), chev + Vec2::new(2.5, 0.0)], chev_stroke);
                            p.line_segment([chev + Vec2::new(2.5, 0.0), chev + Vec2::new(-2.0, 4.0)], chev_stroke);
                        }
                        if cust_resp.clicked() {
                            self.customize_open = !self.customize_open;
                        }

                        if !self.customize_open {
                            ui.painter().text(
                                Pos2::new(full.center().x, 358.0),
                                Align2::CENTER_CENTER,
                                format!("Install folder: {}", self.install_dir),
                                seg(12.0),
                                white(0.55),
                            );
                        } else {
                            let panel = Rect::from_min_max(
                                Pos2::new(40.0, 338.0),
                                Pos2::new(full.right() - 40.0, full.bottom() - 22.0),
                            );
                            ui.painter().rect_filled(panel, CornerRadius::same(12), rgba(22, 27, 42, 0.94));
                            ui.painter().rect_stroke(panel, CornerRadius::same(12), Stroke::new(1.0, white(0.12)), StrokeKind::Inside);

                            let inner = panel.shrink(16.0);
                            ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
                                ui.label(egui::RichText::new("Install Location").size(12.5).color(MUTED));
                                ui.add_space(6.0);
                                let row_h = 32.0;
                                let browse_w = 88.0;
                                let gap = 8.0;
                                let input_w = (inner.width() - browse_w - gap).max(120.0);
                                let (row_rect, _) = ui.allocate_exact_size(Vec2::new(inner.width(), row_h), Sense::hover());
                                let input_rect = Rect::from_min_size(row_rect.min, Vec2::new(input_w, row_h));
                                let browse_rect = Rect::from_min_size(
                                    Pos2::new(input_rect.right() + gap, row_rect.top()),
                                    Vec2::new(browse_w, row_h),
                                );

                                // Launcher-styled rounded dark slate input box.
                                let edit_id = Id::new("setup_install_dir");
                                let focused = ui.ctx().memory(|m| m.has_focus(edit_id));
                                ui.painter().rect_filled(input_rect, CornerRadius::same(8), rgba(11, 15, 26, 0.85));
                                ui.painter().rect_stroke(
                                    input_rect,
                                    CornerRadius::same(8),
                                    Stroke::new(1.0_f32, if focused { rgba(243, 175, 211, 0.75) } else { white(0.16) }),
                                    StrokeKind::Inside,
                                );
                                let edit_inner = Rect::from_min_max(
                                    Pos2::new(input_rect.left() + 10.0, input_rect.top() + 5.0),
                                    Pos2::new(input_rect.right() - 10.0, input_rect.bottom() - 5.0),
                                );
                                ui.scope_builder(egui::UiBuilder::new().max_rect(edit_inner), |ui| {
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.install_dir)
                                            .id(edit_id)
                                            .frame(false)
                                            .desired_width(edit_inner.width())
                                            .font(seg(13.0))
                                            .text_color(TEXT),
                                    );
                                });

                                if self.secondary_button(ui, browse_rect, "setup_browse", "Browse...") {
                                    if let Some(picked) = rfd::FileDialog::new()
                                        .set_directory(&self.install_dir)
                                        .pick_folder()
                                    {
                                        self.install_dir = picked.to_string_lossy().to_string();
                                    }
                                }

                                ui.add_space(12.0);
                                Self::draw_checkbox(ui, &mut self.desktop_shortcut, "Create Desktop shortcut");
                                ui.add_space(4.0);
                                Self::draw_checkbox(ui, &mut self.start_menu_shortcut, "Create Start Menu shortcut");
                            });
                        }
                    }

                    Phase::Installing(pr) => {
                        ui.painter().text(
                            Pos2::new(full.center().x, 268.0),
                            Align2::CENTER_CENTER,
                            &pr.status,
                            seg(14.5),
                            TEXT,
                        );
                        let bar = Rect::from_min_size(Pos2::new(56.0, 298.0), Vec2::new(full.width() - 112.0, 10.0));
                        self.draw_progress_bar(ui, bar, pr.frac);
                        ui.painter().text(
                            Pos2::new(bar.right(), 284.0),
                            Align2::RIGHT_CENTER,
                            format!("{}%", (pr.frac.clamp(0.0, 1.0) * 100.0).floor() as u32),
                            seg(12.0),
                            ACCENT,
                        );
                        ui.painter().text(
                            Pos2::new(full.center().x, 332.0),
                            Align2::CENTER_CENTER,
                            format!("Installing to {}", self.install_dir),
                            seg(12.0),
                            MUTED,
                        );
                        ctx.request_repaint_after(std::time::Duration::from_millis(80));
                    }

                    Phase::Installed { exe, version } => {
                        ui.painter().text(
                            Pos2::new(full.center().x, 238.0),
                            Align2::CENTER_CENTER,
                            "Installation complete".to_string(),
                            seg(16.0),
                            OK_GREEN,
                        );
                        ui.painter().text(
                            Pos2::new(full.center().x, 262.0),
                            Align2::CENTER_CENTER,
                            format!("Denia Launcher v{version} is installed in {}", exe.parent().unwrap_or(&exe).display()),
                            seg(12.0),
                            MUTED,
                        );
                        let launch_r = Rect::from_center_size(Pos2::new(full.center().x, 312.0), Vec2::new(240.0, 46.0));
                        if self.primary_button(ui, launch_r, "launch_denia", "Launch Now", ACCENT, ACCENT_HOVER, BG_DARK) {
                            if let Err(e) = install::launch_installed(&exe) {
                                *self.phase.lock().unwrap() = Phase::Error(e);
                            } else {
                                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                        }
                        let close_r = Rect::from_center_size(Pos2::new(full.center().x, 366.0), Vec2::new(110.0, 30.0));
                        if self.secondary_button(ui, close_r, "done_close", "Finish") {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    }

                    Phase::Error(err) => {
                        ui.painter().text(
                            Pos2::new(full.center().x, 234.0),
                            Align2::CENTER_CENTER,
                            "Something went wrong",
                            seg(16.0),
                            DANGER,
                        );
                        let err_box = Rect::from_min_max(Pos2::new(48.0, 252.0), Pos2::new(full.right() - 48.0, 304.0));
                        ui.scope_builder(egui::UiBuilder::new().max_rect(err_box), |ui| {
                            ui.centered_and_justified(|ui| {
                                ui.label(egui::RichText::new(&err).size(12.5).color(TEXT));
                            });
                        });
                        let retry_r = Rect::from_center_size(Pos2::new(full.center().x - 74.0, 336.0), Vec2::new(136.0, 40.0));
                        if self.primary_button(ui, retry_r, "retry_btn", "Retry", ACCENT, ACCENT_HOVER, BG_DARK) {
                            self.start_install(ctx.clone());
                        }
                        let back_r = Rect::from_center_size(Pos2::new(full.center().x + 74.0, 336.0), Vec2::new(120.0, 40.0));
                        if self.secondary_button(ui, back_r, "back_btn", "Back") {
                            *self.phase.lock().unwrap() = Phase::Ready;
                        }
                    }

                    Phase::UninstallReady(dir) => {
                        // Centered checkbox on a compact translucent row, like the launcher's dark cards.
                        let label_w = 190.0;
                        let row = Rect::from_center_size(Pos2::new(full.center().x, 226.0), Vec2::new(label_w + 56.0, 34.0));
                        ui.painter().rect_filled(row, CornerRadius::same(10), rgba(22, 27, 42, 0.80));
                        ui.painter().rect_stroke(row, CornerRadius::same(10), Stroke::new(1.0, white(0.12)), StrokeKind::Inside);
                        let inner = Rect::from_min_max(Pos2::new(row.left() + 16.0, row.top()), Pos2::new(row.right(), row.bottom()));
                        ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
                            ui.horizontal_centered(|ui| {
                                Self::draw_checkbox(ui, &mut self.clear_user_data, "Also clear all launcher data");
                            });
                        });

                        let btn = Rect::from_center_size(Pos2::new(full.center().x, 278.0), Vec2::new(260.0, 48.0));
                        if self.primary_button(ui, btn, "do_uninstall", "Uninstall", ACCENT, ACCENT_HOVER, BG_DARK) {
                            self.start_uninstall(dir.clone(), ctx.clone());
                        }
                        let cancel_r = Rect::from_center_size(Pos2::new(full.center().x, 326.0), Vec2::new(100.0, 28.0));
                        if Self::text_link(ui, cancel_r, "cancel_uninstall", "Cancel") {
                            if self.from_already {
                                *self.phase.lock().unwrap() = Phase::AlreadyInstalled(install::existing_install().unwrap_or(dir.clone()));
                            } else {
                                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                        }
                        ui.painter().text(
                            Pos2::new(full.center().x, 368.0),
                            Align2::CENTER_CENTER,
                            format!("Install folder: {}", dir.display()),
                            seg(12.0),
                            white(0.55),
                        );
                    }

                    Phase::Uninstalling => {
                        ui.painter().text(
                            Pos2::new(full.center().x, 268.0),
                            Align2::CENTER_CENTER,
                            "Uninstalling Denia Launcher…",
                            seg(14.5),
                            TEXT,
                        );
                        let bar = Rect::from_min_size(Pos2::new(56.0, 298.0), Vec2::new(full.width() - 112.0, 10.0));
                        let t = self.uninst_started.map(|s| s.elapsed().as_secs_f32() / 0.9).unwrap_or(0.5);
                        self.draw_progress_bar(ui, bar, t.min(0.95));
                        ui.painter().text(
                            Pos2::new(full.center().x, 332.0),
                            Align2::CENTER_CENTER,
                            format!("Install folder: {}", self.install_dir),
                            seg(12.0),
                            MUTED,
                        );
                        ctx.request_repaint_after(std::time::Duration::from_millis(40));
                    }

                    Phase::Uninstalled(_) => {
                        ui.painter().text(
                            Pos2::new(full.center().x, 246.0),
                            Align2::CENTER_CENTER,
                            "Denia Launcher has been uninstalled",
                            seg(16.0),
                            OK_GREEN,
                        );
                        let fin = Rect::from_center_size(Pos2::new(full.center().x, 306.0), Vec2::new(240.0, 46.0));
                        if self.primary_button(ui, fin, "uninst_close", "Finish", ACCENT, ACCENT_HOVER, BG_DARK) {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    }
                }
            });
    }
}
