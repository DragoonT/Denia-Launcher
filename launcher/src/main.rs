//! Denia Launcher (UI template): a pure-Rust (egui) launcher that starts the game.
//!
//!   launcher                         open the launcher
//!   launcher --screenshot out.png [--view main|settings|background|notifications|mods|settings-log|log|about] [--size 1260x720] [--wait MS]
//!   launcher --script "..." --out DIR   drive the window with fake input (checks)
//!   launcher --mod-hook SRMI LOADER TARGET SECS PID  (started by the launcher itself when "Use mods" is on; see mods.rs)
//!   launcher --no-elevate               this time without the administrator prompt

#![cfg_attr(not(test), windows_subsystem = "windows")]

mod app;
mod bgmedia;
mod video;
mod gamedl;
mod hoyo;
mod i18n;
mod log;
mod mods;
mod notify;
mod prof;
mod script;
mod settings;
mod theme;
mod ui;
mod win;

use std::sync::{Arc, Mutex};

enum Elevation {
    Already,
    NotAsked,
    Failed(String),
}

/// The "one launcher at a time" lock, held until the process ends.
static INSTANCE: std::sync::OnceLock<win::InstanceGuard> = std::sync::OnceLock::new();

fn arg_value(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1).cloned())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // The mod hook helper (only started by the launcher, only when "Use mods" is on).
    if args.first().map(String::as_str) == Some("--mod-hook") {
        std::process::exit(mods::hook_main(&args[1..]));
    }

    let shot = arg_value(&args, "--screenshot").map(|p| {
        let view_name = arg_value(&args, "--view");
        let view = match view_name.as_deref() {
            Some("settings") => ui::View::Settings(0),
            Some("background") => ui::View::Settings(1),
            Some("notifications") => ui::View::Settings(2),
            Some("mods") => ui::View::Settings(3),
            Some("settings-log") => ui::View::Settings(4),
            Some("about") => ui::View::Settings(5),
            Some("log") => ui::View::Log,
            _ => ui::View::Main,
        };
        let def = match view {
            ui::View::Log => "600x400",
            _ => "1260x720",
        };
        let sz = arg_value(&args, "--size").unwrap_or_else(|| def.into());
        let (w, h) = sz.split_once('x').map(|(a, b)| (a.parse().unwrap_or(1260.0), b.parse().unwrap_or(720.0))).unwrap_or((1260.0, 720.0));
        let wait_frames = arg_value(&args, "--wait").and_then(|m| m.parse::<u64>().ok()).unwrap_or(0) / 16;
        ui::Shot { path: p.into(), view, size: [w, h], wait_frames }
    });

    // `--script "..." --out DIR`: drive the real window with fake input (checks only)
    // (`--script @file.txt` reads the steps from a UTF-8 file)
    let script = arg_value(&args, "--script").map(|s| {
        let src = match s.strip_prefix('@') {
            Some(f) => std::fs::read_to_string(f).unwrap_or_default(),
            None => s,
        };
        script::parse(&src, arg_value(&args, "--out").unwrap_or_else(|| ".".into()).into())
    });

    if args.iter().any(|a| a == "--profile-ui") {
        let frames = arg_value(&args, "--frames").and_then(|s| s.parse().ok()).unwrap_or(90);
        let out = arg_value(&args, "--out").map(std::path::PathBuf::from).unwrap_or_else(|| {
            std::env::temp_dir().join("denia_ui_profile.txt")
        });
        let gif = arg_value(&args, "--gif").map(std::path::PathBuf::from);
        crate::prof::start(out, frames);
        let _ = crate::prof::OPTS.set(crate::prof::Opts { gif });
    }
    // `--fake-game DIR` / `--simulate-predownload` (checks only, with --screenshot/--script):
    // Settings > General > Game Download looks at DIR / lists a pretend pre-download, and its
    // buttons only pretend (nothing is downloaded or changed, settings are not written)
    if shot.is_some() || script.is_some() {
        if let Some(d) = arg_value(&args, "--fake-game") {
            let _ = gamedl::FAKE_GAME.set(d.into());
        }
        if args.iter().any(|a| a == "--simulate-predownload") {
            gamedl::SIMULATE.store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }
    let st = settings::Settings::load();
    i18n::set(&st.language);
    // One launcher at a time (two of them would fight over the same window and files
    // setting). A second start brings the first window to the front and ends. Not for
    // screenshots; --script checks only with DENIA_INSTANCE_NAME set (their
    // own name, so a test launcher never meets the real one).
    let want_instance = shot.is_none() && (script.is_none() || std::env::var_os("DENIA_INSTANCE_NAME").is_some());
    // an elevated restart is started while the old copy is still closing: wait for it
    let restarted = args.iter().any(|a| a == "--elevated");
    let mut instance = None;
    if want_instance {
        match win::acquire_instance(if restarted { 20_000 } else { 0 }) {
            Some(g) => instance = Some(g),
            None => {
                win::ping_instance();
                return;
            }
        }
    }
    // Administrator rights like HoYoPlay: open again through the UAC prompt and quit this copy.
    // Never for checks (--script, --screenshot), never from a dev build,
    // never twice (--elevated marks the copy the prompt started).
    let elevation = if win::is_elevated() {
        Elevation::Already
    } else if !st.run_launcher_as_admin
        || shot.is_some()
        || script.is_some()
        || args.iter().any(|a| a == "--elevated" || a == "--no-elevate" || a == "--print-key-status")
        || settings::home().dev_repo.is_some()
    {
        Elevation::NotAsked
    } else {
        let mut params: Vec<String> = args.iter().map(|a| if a.contains([' ', '"']) || a.is_empty() { format!("\"{}\"", a.replace('"', "\\\"")) } else { a.clone() }).collect();
        params.push("--elevated".into());
        // the elevated copy takes over the "one launcher" lock
        drop(instance.take());
        match win::relaunch_elevated(&params.join(" ")) {
            // Yes: the elevated copy is starting. No/Cancel (ERROR_CANCELLED 1223): do not
            // open a non-elevated window. Either way this process exits with no UI.
            Ok(true) | Ok(false) => return,
            Err(e) => Elevation::Failed(e),
        }
    };
    if want_instance && instance.is_none() {
        // asking for administrator rights failed: carry on in this copy
        match win::acquire_instance(2_000) {
            Some(g) => instance = Some(g),
            None => {
                win::ping_instance();
                return;
            }
        }
    }
    if let Some(g) = instance.take() {
        // kept for the whole run (never dropped: the system releases it when the process ends)
        let _ = INSTANCE.set(g);
    }
    let log = Arc::new(log::Log::new());
    if shot.is_none() {
        log::Bridge::install(log.clone());
        let plog = log.clone();
        let default_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            plog.err(format!("[Crash] {info}"));
            default_hook(info);
        }));
        notify::init();
        match &elevation {
            Elevation::Already => log.info("[Admin] Running as administrator: the game starts without another prompt"),
            Elevation::Failed(e) => log.warn(format!("[Admin] Could not ask for administrator rights ({e}): running without them")),
            Elevation::NotAsked => {}
        }
    }

    let size = match &shot {
        Some(s) => s.size,
        None => st.window,
    };
    let icon = image::load_from_memory(include_bytes!("../assets/denia-launcher-icon.png")).ok().map(|i| {
        let i = i.to_rgba8();
        egui::IconData { width: i.width(), height: i.height(), rgba: i.into_raw() }
    });
    let mut vb = egui::ViewportBuilder::default()
        .with_title(ui::TITLE)
        .with_inner_size(size)
        .with_min_inner_size([1024.0, 600.0])
        .with_decorations(false)
        .with_resizable(true);
    if shot.is_some() {
        vb = vb.with_min_inner_size([300.0, 200.0]).with_active(false);
    }
    if script.is_some() {
        vb = vb.with_active(false);
    }
    if let Some(i) = icon {
        vb = vb.with_icon(Arc::new(i));
    }
    let options = eframe::NativeOptions { viewport: vb, ..Default::default() };
    let st = Arc::new(Mutex::new(st));
    let is_shot = shot.is_some();
    let has_script = script.is_some();
    let _ = eframe::run_native(
        ui::TITLE,
        options,
        Box::new(move |cc| {
            let sh = Arc::new(app::Shared {
                phase: Mutex::new(app::Phase::Idle),
                svc_status: Mutex::new("Idle".into()),
                hwnd: Mutex::new(0),
                open_settings: Mutex::new(false),
                open_log: Mutex::new(false),
                quit: Mutex::new(false),
                ctx: cc.egui_ctx.clone(),
            });
            if let Some(g) = INSTANCE.get() {
                // another start of the launcher asks this window to come forward
                let (ctx, sh) = (cc.egui_ctx.clone(), sh.clone());
                g.on_show(move || {
                    win::restore_window(*sh.hwnd.lock().unwrap());
                    ctx.request_repaint();
                });
            }
            if has_script {
                // --script checks: a window nobody looks at may get no frames, and the script
                // only moves on in frames; a repaint every 100 ms keeps its timings real
                let ctx = cc.egui_ctx.clone();
                std::thread::spawn(move || loop {
                    std::thread::sleep(std::time::Duration::from_millis(100));
                    ctx.request_repaint();
                });
            }
            let core = app::Core { st, log, sh };
            let mut ui = ui::Ui0::new(cc, core.clone(), shot);
            ui.script = script;
            core.check_access(!is_shot && !crate::prof::enabled());
            Ok(Box::new(ui::LaunchApp { ui: std::sync::Arc::new(std::sync::Mutex::new(ui)) }))
        }),
    );
}
