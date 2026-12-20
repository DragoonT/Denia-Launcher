//! Windows toasts (Action Center) and the tray icon.
//!
//! Toasts use the launcher's own AppUserModelID, registered for this Windows user under
//! `HKCU\Software\Classes\AppUserModelId\DragoonT.DeniaLauncher` with the name
//! "Denia Launcher" and its icon, so they show and group under that name like Discord's.
//! The icon file the toast needs is written once to `<launcher folder>\.denia\icon.png`.

#[allow(unused_imports)]
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[allow(dead_code)]
pub const AUMID: &str = "DragoonT.DeniaLauncher";
pub const APP_NAME: &str = "Denia Launcher";
#[allow(dead_code)]
const ICON_PNG: &[u8] = include_bytes!("../assets/denia-launcher-icon.png");

/// Once at start: registers the AppUserModelID and uses it for this process (taskbar too).
pub fn init() {
    #[cfg(windows)]
    {
        let wide: Vec<u16> = AUMID.encode_utf16().chain(Some(0)).collect();
        unsafe {
            windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(wide.as_ptr());
        }
        std::thread::spawn(|| {
            let icon = crate::settings::app_dir().join(".denia").join("icon.png");
            if std::fs::read(&icon).ok().as_deref() != Some(ICON_PNG) {
                if let Some(d) = icon.parent() {
                    let _ = std::fs::create_dir_all(d);
                    hide(d);
                }
                let _ = std::fs::write(&icon, ICON_PNG);
            }
            let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
            if let Ok((k, _)) = hkcu.create_subkey(format!(r"Software\Classes\AppUserModelId\{AUMID}")) {
                let _ = k.set_value("DisplayName", &APP_NAME);
                let _ = k.set_value("IconUri", &icon.display().to_string());
                let _ = k.set_value("IconBackgroundColor", &"0");
            }
        });
    }
}

#[cfg(windows)]
fn hide(p: &std::path::Path) {
    use std::os::windows::ffi::OsStrExt;
    let w: Vec<u16> = p.as_os_str().encode_wide().chain(Some(0)).collect();
    unsafe {
        windows_sys::Win32::Storage::FileSystem::SetFileAttributesW(w.as_ptr(), windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_HIDDEN);
    }
}

/// A toast, unless Settings > Notifications turned them off. Never blocks the caller.
pub fn toast(enabled: bool, title: &str, body: &str, log: &crate::log::Log) {
    if !enabled {
        return;
    }
    #[cfg(windows)]
    {
        let (t, b) = (title.to_string(), body.to_string());
        let r = std::thread::spawn(move || {
            let icon = crate::settings::app_dir().join(".denia").join("icon.png");
            tauri_winrt_notification::Toast::new(AUMID)
                .title(&t)
                .text1(&b)
                .icon(&icon, tauri_winrt_notification::IconCrop::Square, APP_NAME)
                .show()
                .map_err(|e| e.to_string())
        })
        .join()
        .unwrap_or_else(|_| Err("toast thread panicked".into()));
        match r {
            Ok(()) => log.info(format!("[Notify] {title}")),
            Err(e) => log.warn(format!("[Notify] Could not show \"{title}\": {e}")),
        }
    }
    #[cfg(not(windows))]
    log.info(format!("[Notify] {title}: {body}"));
}

type Action = Box<dyn Fn(bool) + Send + Sync>;
/// What the tray menu does (true = Quit), kept so `--script "tray quit"` can check it.
static TRAY_ACTION: std::sync::Mutex<Option<Action>> = std::sync::Mutex::new(None);

/// `--script` only: does what the tray menu's "Open" or "Quit" item does.
pub fn tray_action(quit: bool) -> bool {
    match TRAY_ACTION.lock().unwrap().as_ref() {
        Some(f) => {
            f(quit);
            true
        }
        None => false,
    }
}

/// The tray icon shown while the launcher is minimized to the tray.
pub struct Tray {
    #[cfg(windows)]
    _icon: tray_icon::TrayIcon,
    pub quit: Arc<AtomicBool>,
}

impl Tray {
    /// Must be made on the UI thread. "Open" / a click shows the window, "Quit" shows it and
    /// asks it to close for real (the frame sees `quit`).
    pub fn new(ctx: egui::Context, hwnd: isize) -> Option<Tray> {
        let quit = Arc::new(AtomicBool::new(false));
        #[cfg(windows)]
        {
            use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
            let open = MenuItem::new("Open Denia Launcher", true, None);
            let exit = MenuItem::new("Quit", true, None);
            let menu = Menu::new();
            menu.append_items(&[&open, &PredefinedMenuItem::separator(), &exit]).ok()?;
            let img = image::load_from_memory(ICON_PNG).ok()?.resize(32, 32, image::imageops::FilterType::Lanczos3).to_rgba8();
            let (w, h) = img.dimensions();
            let icon = tray_icon::Icon::from_rgba(img.into_raw(), w, h).ok()?;
            let tray = tray_icon::TrayIconBuilder::new().with_tooltip(APP_NAME).with_icon(icon).with_menu(Box::new(menu)).with_menu_on_left_click(false).build().ok()?;
            let (open_id, exit_id) = (open.id().clone(), exit.id().clone());
            let show = {
                let ctx = ctx.clone();
                move || {
                    // SW_RESTORE: SW_SHOW alone was not enough for a window hidden this way
                    use windows_sys::Win32::UI::WindowsAndMessaging::{SetForegroundWindow, ShowWindow, SW_RESTORE};
                    unsafe {
                        ShowWindow(hwnd as _, SW_RESTORE);
                        SetForegroundWindow(hwnd as _);
                    }
                    ctx.request_repaint();
                }
            };
            let (s3, q3) = (show.clone(), quit.clone());
            *TRAY_ACTION.lock().unwrap() = Some(Box::new(move |quit: bool| {
                if quit {
                    q3.store(true, Ordering::SeqCst);
                }
                s3();
            }));
            let s2 = show.clone();
            let q = quit.clone();
            MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
                if e.id == exit_id {
                    q.store(true, Ordering::SeqCst);
                    s2();
                } else if e.id == open_id {
                    s2();
                }
            })));
            tray_icon::TrayIconEvent::set_event_handler(Some(move |e: tray_icon::TrayIconEvent| {
                if let tray_icon::TrayIconEvent::Click { button: tray_icon::MouseButton::Left, button_state: tray_icon::MouseButtonState::Up, .. } | tray_icon::TrayIconEvent::DoubleClick { .. } = e {
                    show();
                }
            }));
            return Some(Tray { _icon: tray, quit });
        }
        #[cfg(not(windows))]
        {
            let _ = (ctx, hwnd);
            Some(Tray { quit })
        }
    }
}
