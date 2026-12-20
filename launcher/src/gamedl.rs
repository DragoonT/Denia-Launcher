//! Template stub: the public template has no game download.
//! It only reads the installed game version from the game folder's config.ini.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::{Mutex, OnceLock};

pub const SUPPORTED: &str = "4.7.0";
pub const LANGS: [(&str, &str); 4] = [("en-us", "English"), ("ja-jp", "Japanese"), ("zh-cn", "Chinese(PRC)"), ("ko-kr", "Korean")];

pub fn lang_name(code: &str) -> &'static str {
    LANGS.iter().find(|(k, _)| *k == code).map(|(_, n)| *n).unwrap_or("English")
}

pub static FAKE_GAME: OnceLock<PathBuf> = OnceLock::new();
pub static SIMULATE: AtomicBool = AtomicBool::new(false);

pub fn checks_only() -> bool {
    FAKE_GAME.get().is_some() || SIMULATE.load(SeqCst)
}

#[derive(Clone)]
pub struct Branch {
    pub tag: String,
}

pub type Size = (u64, u64);

#[derive(Clone)]
pub struct Status {
    pub main: Branch,
    pub pre: Option<Branch>,
    pub installed: Option<String>,
    pub langs: Vec<String>,
}

pub fn installed_version(dir: &Path) -> Option<String> {
    let s = std::fs::read_to_string(dir.join("config.ini")).ok()?;
    s.lines().find_map(|l| l.trim().strip_prefix("game_version=").map(|v| v.trim().to_string())).filter(|v| !v.is_empty())
}

pub fn check(dir: Option<&Path>) -> Result<Status, String> {
    let installed = dir.and_then(installed_version);
    Ok(Status { main: Branch { tag: SUPPORTED.into() }, pre: None, installed, langs: Vec::new() })
}

pub fn versions(st: &Status) -> Vec<(String, String)> {
    let mut v = vec![(SUPPORTED.to_string(), format!("{SUPPORTED}  ·  Recommended"))];
    if st.main.tag != SUPPORTED {
        v.push((st.main.tag.clone(), format!("{}  ·  Latest", st.main.tag)));
    }
    v
}

pub fn offers(st: &Status, tag: &str, _lang: &str, has_game: bool) -> (Vec<(&'static str, Action, Size)>, String) {
    if has_game && st.installed.as_deref() == Some(tag) {
        (vec![], "Installed".into())
    } else {
        (vec![], "Game download is not included in this template.".into())
    }
}

pub fn unsupported(_act: &Action, _st: &Status) -> Option<String> {
    None
}

#[cfg(windows)]
pub fn free_space(dir: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    let mut p = dir.to_path_buf();
    while !p.exists() {
        p = p.parent()?.to_path_buf();
    }
    let w: Vec<u16> = p.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut free = 0u64;
    let ok = unsafe { windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(w.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) };
    (ok != 0).then_some(free)
}
#[cfg(not(windows))]
pub fn free_space(_dir: &Path) -> Option<u64> {
    None
}

pub struct Shared {
    pub status: Mutex<Option<Result<Status, String>>>,
    pub checking: AtomicBool,
    pub running: AtomicBool,
    pub result: Mutex<Option<Result<String, String>>>,
    pub progress: Progress,
}

impl Default for Shared {
    fn default() -> Self {
        Shared { status: Mutex::new(None), checking: AtomicBool::new(false), running: AtomicBool::new(false), result: Mutex::new(None), progress: Progress::default() }
    }
}

impl Shared {
    pub fn refresh(self: &std::sync::Arc<Self>, dir: Option<PathBuf>, repaint: impl Fn() + Send + 'static) {
        if self.checking.swap(true, SeqCst) {
            return;
        }
        let r = check(dir.as_deref());
        *self.status.lock().unwrap() = Some(r);
        self.checking.store(false, SeqCst);
        repaint();
    }
    pub fn start(self: &std::sync::Arc<Self>, _dir: PathBuf, _act: Action, done: impl FnOnce(&Result<String, String>) + Send + 'static, repaint: impl Fn() + Send + Clone + 'static) {
        let r = Err("Game download is not included in this template.".to_string());
        done(&r);
        *self.result.lock().unwrap() = Some(r);
        repaint();
    }
}

#[derive(Default)]
pub struct Progress {
    pub done: AtomicU64,
    pub total: AtomicU64,
    pub stage: Mutex<String>,
    pub cancel: AtomicBool,
}

impl Progress {
    pub fn fraction(&self) -> f32 {
        let t = self.total.load(SeqCst);
        if t == 0 { 0.0 } else { (self.done.load(SeqCst) as f64 / t as f64).min(1.0) as f32 }
    }
}

pub const PAUSED: &str = "Paused";

#[derive(Clone)]
pub enum Action {
    Install(String),
    InstallVoice(String),
    Predownload(Branch),
    Update(Branch),
}

pub fn gb(n: u64) -> String {
    format!("{:.1} GB", n as f64 / 1e9)
}
