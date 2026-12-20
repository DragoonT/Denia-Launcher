#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use denia_setup::install;
use denia_setup::Args;
use denia_setup::ui;

use std::path::PathBuf;

fn parse_args() -> Args {
    let mut a = Args { uninstall: false, dir: None, install: false, desktop: true, start_menu: true, go: false, clear_user_data: true, temp_uninstall: false };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--uninstall" | "/uninstall" => a.uninstall = true,
            "--install" => a.install = true,
            "--go" => a.go = true,
            "--dir" => a.dir = it.next().map(PathBuf::from),
            "--temp-uninstall" => a.temp_uninstall = true,
            "--clear" => a.clear_user_data = it.next().as_deref() != Some("0"),
            "--desktop" => a.desktop = it.next().as_deref() != Some("0"),
            "--startmenu" => a.start_menu = it.next().as_deref() != Some("0"),
            _ => {}
        }
    }
    a
}

fn main() -> eframe::Result<()> {
    let mut args = parse_args();
    // Double-clicking uninstall.exe in the install folder opens the Uninstall dialog directly.
    if let Ok(exe) = std::env::current_exe() {
        args.uninstall = install::is_uninstall_invocation(args.uninstall, &exe);
    }
    // Uninstalling from inside the install folder: continue from a copy in %TEMP% so uninstall.exe
    // and the install folder are not locked by this process and can be deleted during uninstall.
    if args.uninstall && !args.temp_uninstall && install::relaunch_uninstall_from_temp(&args) {
        return Ok(());
    }
    if args.temp_uninstall {
        let _ = std::env::set_current_dir(std::env::temp_dir());
    }
    let temp_uninstall = args.temp_uninstall;
    // Window icon: the 64x64 Denia frame converted at build time (raw RGBA, no decoding at startup).
    // Without an explicit icon, eframe shows its own generic "e" icon on the taskbar.
    let icon = egui::IconData {
        rgba: include_bytes!(concat!(env!("OUT_DIR"), "/window_icon_64.rgba")).to_vec(),
        width: 64,
        height: 64,
    };
    let vp = egui::ViewportBuilder::default()
        .with_title("Denia Launcher Setup")
        .with_inner_size([640.0, 410.0])
        .with_resizable(false)
        .with_decorations(false)
        .with_icon(icon);
    let opts = eframe::NativeOptions {
        viewport: vp,
        ..Default::default()
    };
    eframe::run_native(
        "Denia Launcher Setup",
        opts,
        Box::new(move |cc| Ok(Box::new(ui::SetupApp::new(&cc.egui_ctx, args)))),
    )?;
    if temp_uninstall {
        if let Ok(exe) = std::env::current_exe() {
            install::schedule_temp_self_delete(&exe);
        }
    }
    Ok(())
}
