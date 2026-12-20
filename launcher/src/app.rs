//! Launcher state and the work behind each button (threads), separate from drawing (ui.rs).

use crate::log::Log;
use crate::settings::Settings;
/// Launcher version, from Cargo.toml.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

use crate::win;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    Idle,
    Starting(String),
    GameRunning,
    Stopping,
}



pub struct Shared {
    pub phase: Mutex<Phase>,
    /// The "Status:" line in Settings > General.
    pub svc_status: Mutex<String>,
    pub hwnd: Mutex<isize>,
    pub open_settings: Mutex<bool>,
    /// Open Settings on the Log tab.
    pub open_log: Mutex<bool>,
    pub quit: Mutex<bool>,
    pub ctx: egui::Context,
}

impl Shared {
    pub fn phase(&self) -> Phase {
        self.phase.lock().unwrap().clone()
    }
    pub fn set_phase(&self, p: Phase) {
        *self.phase.lock().unwrap() = p;
        self.ctx.request_repaint();
    }
    pub fn set_status(&self, s: &str) {
        *self.svc_status.lock().unwrap() = s.into();
        self.ctx.request_repaint();
    }
}

pub struct Core {
    pub st: Arc<Mutex<Settings>>,
    pub log: Arc<Log>,
    pub sh: Arc<Shared>,
}

impl Clone for Core {
    fn clone(&self) -> Self {
        Core { st: self.st.clone(), log: self.log.clone(), sh: self.sh.clone() }
    }
}



impl Core {
    pub fn settings(&self) -> Settings {
        self.st.lock().unwrap().clone()
    }
    pub fn edit(&self, f: impl FnOnce(&mut Settings)) {
        let mut g = self.st.lock().unwrap();
        f(&mut g);
        g.save();
    }
    /// The template has no gated features, so no tab or button is hidden.
    pub fn access_granted(&self) -> bool {
        false
    }

    /// Starts the launcher.
    pub fn check_access(&self, start: bool) {
        if start {
            self.on_start();
        }
    }


    /// Startup.
    pub fn on_start(&self) {
        let me = self.clone();
        std::thread::spawn(move || {
            me.log.ok("Launcher started");
        });
    }







    /// The Start Game button: start the game and watch until it closes.
    pub fn launch(&self) {
        let me = self.clone();
        std::thread::spawn(move || {
            let s = me.settings();
            if s.game_path.trim().is_empty() || !Path::new(&s.game_path).is_file() {
                me.log.err("Please set StarRail.exe path first.");
                me.sh.set_status("Error");
                *me.sh.open_settings.lock().unwrap() = true;
                me.sh.ctx.request_repaint();
                return;
            }
            me.sh.set_status("Starting…");
            me.sh.set_phase(Phase::Starting("Starting…".into()));
            me.log.info("Launching the game…");
            me.run_game(&s);
        });
    }



    /// "Use mods" is on: make sure the loader is downloaded and configured, then start the hook
    /// helper. Called right before the game starts (never when the setting is off). A problem is
    /// logged and the game still starts, without mods.
    fn prepare_mods(&self, s: &Settings, target: &str) -> Option<crate::mods::Hook> {
        use crate::mods;
        let wake = || self.sh.ctx.request_repaint();
        let log = |m: String| {
            if m.contains("failed") {
                self.log.err(m)
            } else {
                self.log.info(m)
            }
        };
        if let Err(e) = mods::ensure_installed(&wake, &log) {
            self.log.err(format!("[Mods] The mod loader is not available ({e}); starting the game without mods"));
            return None;
        }
        let lay = mods::Layout::current();
        let me = std::env::current_exe().ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string())).unwrap_or_else(|| "DeniaLauncher.exe".into());
        if let Err(e) = mods::configure_ini(&lay, target, &me, mods::screen_size()) {
            self.log.err(format!("[Mods] Could not prepare d3dx.ini ({e}); starting the game without mods"));
            return None;
        }
        let found = mods::game_folder_conflicts(Path::new(&s.game_path));
        if !found.is_empty() {
            self.log.warn(format!("[Mods] The game folder has its own copy of {}: another 3DMigoto would load twice. Remove it (this launcher never touches the game folder).", found.join(" and ")));
        }
        if s.run_game_as_admin && !win::is_elevated() {
            self.log.warn("[Mods] The game starts as administrator but this launcher does not, so Windows will not let the mod loader into it. Turn on General > Run the launcher as administrator.");
        }
        let (on, total) = mods::count_enabled(&lay);
        match mods::start_hook(&lay, target, 180) {
            Ok(h) => {
                self.log.info(format!("[Mods] Loader hooked ({on} of {total} mods on)"));
                Some(h)
            }
            Err(e) => {
                self.log.err(format!("[Mods] Could not load mods: {e}; starting the game without mods"));
                None
            }
        }
    }

    /// After the game closes (or a launch that failed): the launcher shown and in front again,
    /// and the Commands window that was open while launching closed (a pending open dropped).
    fn back_from_game(&self, hwnd: isize) {
        win::show_window(hwnd, true);
        win::restore_window(hwnd);
        self.sh.ctx.request_repaint();
    }

    fn run_game(&self, s: &Settings) {
        let game = PathBuf::from(&s.game_path);
        let name = game.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let dir = game.parent().map(|d| d.to_string_lossy().to_string());
        if win::process_running(&name) {
            self.log.warn(format!("[Game] {name} is already running"));
            if s.use_mods {
                self.log.warn("[Mods] The game is already running: mods are loaded only when it starts from this launcher");
            }
        } else {
            if let Some(d) = game.parent() {
                let n = clear_web_cache(d);
                if n > 0 {
                    self.log.info(format!("[Game] Cleared the game's web page cache ({n}), so Register / Forgot password open the Denia pages"));
                }
            }
            let hook = if s.use_mods { self.prepare_mods(s, &name) } else { None };
            let r = win::shell_execute(&s.game_path, dir.as_deref(), s.run_game_as_admin)
                .or_else(|e| if s.run_game_as_admin { self.log.warn("[Game] Admin denied, launching normally..."); win::shell_execute(&s.game_path, dir.as_deref(), false) } else { Err(e) });
            if let Err(e) = r {
                if let Some(h) = hook {
                    h.cancel();
                }
                self.log.err(format!("[Game] Launch failed: {e}"));
                self.log.info("Game launched: no");
                self.back_from_game(*self.sh.hwnd.lock().unwrap());
                self.sh.set_phase(Phase::Idle);
                return;
            }
            self.log.ok(format!("[Game] Launched {}", s.game_path));
            if let Some(h) = hook {
                let log = self.log.clone();
                std::thread::spawn(move || {
                    let ok = h.finish(|l| {
                        if l.starts_with("UNHOOKED") {
                            log.info("[Mods] Hook removed again; nothing stays installed");
                        }
                    });
                    if ok {
                        log.ok("[Mods] 3DMigoto is loaded in the game");
                    } else {
                        log.warn("[Mods] 3DMigoto was not seen in the game. If the game runs as administrator, run the launcher as administrator too; also check antivirus and that no other mod loader is running.");
                    }
                });
            }
        }
        self.log.info("Game launched: yes");
        self.sh.set_phase(Phase::GameRunning);
        let hwnd = *self.sh.hwnd.lock().unwrap();
        // wait for the game to show up (it may relaunch itself through UAC)
        let t0 = Instant::now();
        while !win::process_running(&name) {
            if t0.elapsed() > Duration::from_secs(90) {
                self.log.warn("[Game] Did not see the game start; launcher restored");
                self.back_from_game(hwnd);
                self.sh.set_phase(Phase::Idle);
                return;
            }
            std::thread::sleep(Duration::from_millis(1000));
        }
        crate::notify::toast(s.notifications, "Game started", &format!("{name} is running."), &self.log);
        win::show_window(hwnd, false);
        while win::process_running(&name) {
            std::thread::sleep(Duration::from_millis(2000));
        }
        self.back_from_game(hwnd);
        self.log.info("[Game] Closed, launcher restored");
        crate::notify::toast(self.settings().notifications, "Game closed", &format!("{name} has closed."), &self.log);
        self.sh.set_status("Idle");
        self.sh.set_phase(Phase::Idle);
    }


    /// Menu > Add Desktop Shortcut: a Desktop .lnk to this DeniaLauncher.exe (its icon, its folder as working directory).
    pub fn add_desktop_shortcut(&self) {
        let r = std::env::current_exe().map_err(|e| e.to_string()).and_then(|exe| create_shortcut(&exe, None));
        match r {
            Ok(lnk) => {
                self.log.ok(format!("[Shortcut] Desktop shortcut added: {}", lnk.display()));
                crate::notify::toast(true, "Denia Launcher", "Desktop shortcut added", &self.log);
            }
            Err(e) => {
                self.log.err(format!("[Shortcut] {e}"));
                crate::notify::toast(true, "Denia Launcher", &format!("Could not add the desktop shortcut: {e}"), &self.log);
            }
        }
    }

    /// Menu > Repair Now: clears the game's cached web pages (not while it runs).
    pub fn repair(&self) {
        let s = self.settings();
        let game = PathBuf::from(&s.game_path);
        let name = game.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let msg = if !game.is_file() {
            "game path not set, web cache skipped".to_string()
        } else if win::process_running(&name) {
            "game is running, web cache kept".to_string()
        } else if let Some(d) = game.parent() {
            format!("cleared {} web cache folder(s)", clear_web_cache(d))
        } else {
            String::new()
        };
        let msg = format!("Repair done: {msg}.");
        self.log.ok(format!("[Repair] {msg}"));
        crate::notify::toast(true, "Denia Launcher", &msg, &self.log);
    }


}

/// The game's webview keeps the game's own Register / Forgot password pages in its HTTP cache
/// (StarRail_Data/webCaches/<sdk version>/Cache) and shows them without asking the network, so the
/// Denia page would never load. Dropped before each start (cookies and storage stay). The number cleared.
fn clear_web_cache(game_dir: &std::path::Path) -> usize {
    let caches = game_dir.join("StarRail_Data").join("webCaches");
    std::fs::read_dir(caches).into_iter().flatten().flatten().filter(|e| std::fs::remove_dir_all(e.path().join("Cache")).is_ok()).count()
}

#[cfg(test)]
mod web_cache_tests {
    #[test]
    fn only_the_http_cache_goes() {
        let d = std::env::temp_dir().join(format!("denia-webcache-{}", std::process::id()));
        let v = d.join("StarRail_Data/webCaches/2.54.0.0");
        std::fs::create_dir_all(v.join("Cache/Cache_Data")).unwrap();
        std::fs::create_dir_all(v.join("Local Storage")).unwrap();
        assert_eq!(super::clear_web_cache(&d), 1);
        assert!(!v.join("Cache").exists() && v.join("Local Storage").exists());
        assert_eq!(super::clear_web_cache(&d), 0);
        std::fs::remove_dir_all(&d).unwrap();
    }
}

/// Writes `Denia Launcher.lnk` (target `exe`, working directory = its folder, the exe's icon) into `dir`,
/// or the user's Desktop when None. Returns the .lnk path.
#[cfg(windows)]
fn create_shortcut(exe: &Path, dir: Option<&Path>) -> Result<PathBuf, String> {
    use std::os::windows::process::CommandExt;
    const PS: &str = "$d=$env:DENIA_LNK_DIR; if(-not $d){$d=[Environment]::GetFolderPath('Desktop')}; $l=Join-Path $d 'Denia Launcher.lnk'; $s=(New-Object -ComObject WScript.Shell).CreateShortcut($l); $s.TargetPath=$env:DENIA_EXE; $s.WorkingDirectory=Split-Path $env:DENIA_EXE; $s.IconLocation=$env:DENIA_EXE+',0'; $s.Save(); $l";
    let mut c = std::process::Command::new("powershell");
    c.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", PS]).env("DENIA_EXE", exe).creation_flags(0x0800_0000);
    if let Some(d) = dir {
        c.env("DENIA_LNK_DIR", d);
    }
    let o = c.output().map_err(|e| e.to_string())?;
    if !o.status.success() {
        return Err(String::from_utf8_lossy(&o.stderr).trim().to_string());
    }
    Ok(PathBuf::from(String::from_utf8_lossy(&o.stdout).trim()))
}

#[cfg(not(windows))]
fn create_shortcut(_exe: &Path, _dir: Option<&Path>) -> Result<PathBuf, String> {
    Err("desktop shortcuts are only made on Windows".into())
}

#[cfg(all(test, windows))]
mod shortcut_tests {
    #[test]
    fn shortcut_points_at_the_exe() {
        let d = std::env::temp_dir().join(format!("denia-lnk-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let exe = std::env::current_exe().unwrap();
        let lnk = super::create_shortcut(&exe, Some(&d)).unwrap();
        assert_eq!(lnk, d.join("Denia Launcher.lnk"));
        assert!(lnk.is_file());
        std::fs::remove_dir_all(&d).unwrap();
    }
}

