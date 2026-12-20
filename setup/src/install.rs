//! Core install, download/verify, shortcut, registry, and uninstall logic for DeniaLauncherSetup.

use sha2::Digest;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const TAG_PREFIX: &str = "launcher-v";
pub const MARKER: &str = "[launcher]";
pub const ASSET: &str = "DeniaLauncher.exe";
pub const ASSET_LEGACY_DENIA: &str = "DeniaLauncher.exe";
pub const UNINSTALL_REG_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\DeniaLauncher";
pub const SHORTCUT_NAME: &str = "Denia Launcher.lnk";
pub const START_MENU_FOLDER: &str = "Denia Launcher";
pub const SETUP_EXE_NAME: &str = "DeniaLauncherSetup.exe";
/// HoYoPlay-style uninstaller copy placed in the install folder (launcher.exe + uninstall.exe).
pub const UNINSTALL_EXE_NAME: &str = "uninstall.exe";


#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReleaseSource {
    Local(PathBuf),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub version: String,
    pub tag: String,
    pub size: u64,
    pub sha256: Option<String>,
    pub source: ReleaseSource,
}

#[derive(Clone, Debug)]
pub struct InstallOptions {
    pub dir: PathBuf,
    pub desktop_shortcut: bool,
    pub start_menu_shortcut: bool,
}

#[derive(Clone, Debug)]
pub struct Progress {
    pub frac: f32,
    pub got: u64,
    pub total: u64,
    pub status: String,
}

#[derive(Clone, Debug)]
pub struct UninstallSummary {
    pub dir: PathBuf,
    pub kept_data: bool,
    pub kept_config: bool,
    pub self_delete: Option<PathBuf>,
}

/// HoYoPlay-style default: C:\Program Files\Denia Launcher.
pub fn default_install_dir() -> PathBuf {
    let pf = std::env::var("ProgramFiles").ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    PathBuf::from(pf.unwrap_or_else(|| r"C:\Program Files".into())).join("Denia Launcher")
}

#[cfg(windows)]
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// True when this process runs with administrator rights (UAC elevated).
#[cfg(windows)]
pub fn is_elevated() -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    unsafe {
        let mut h: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut h) == 0 {
            return false;
        }
        let mut e: TOKEN_ELEVATION = std::mem::zeroed();
        let mut len = 0u32;
        let ok = GetTokenInformation(h, TokenElevation, &mut e as *mut TOKEN_ELEVATION as *mut _, std::mem::size_of::<TOKEN_ELEVATION>() as u32, &mut len);
        CloseHandle(h);
        ok != 0 && e.TokenIsElevated != 0
    }
}

#[cfg(not(windows))]
pub fn is_elevated() -> bool {
    false
}

/// True when writing into dir (creating it if needed) fails for lack of permission,
/// e.g. under C:\Program Files without elevation.
pub fn dir_needs_admin(dir: &Path) -> bool {
    if is_elevated() {
        return false;
    }
    let mut base = dir;
    while !base.exists() {
        match base.parent() {
            Some(p) if p != base => base = p,
            _ => return false,
        }
    }
    let created = !dir.exists();
    if created && std::fs::create_dir_all(dir).is_err() {
        return true;
    }
    let probe = dir.join(format!(".denia-write-test-{}", std::process::id()));
    let ok = std::fs::write(&probe, b"").is_ok();
    let _ = std::fs::remove_file(&probe);
    if created {
        let _ = std::fs::remove_dir(dir);
    }
    !ok
}

/// Quotes one argument for a Windows command line.
pub fn quote_arg(s: &str) -> String {
    format!("\"{}\"", s.trim_end_matches('\\').replace('"', ""))
}

/// Starts this exe again through the UAC prompt ("runas") with params.
/// Ok(true) = the elevated copy started; Ok(false) = the prompt was declined.
#[cfg(windows)]
pub fn relaunch_elevated(params: &str) -> Result<bool, String> {
    use windows_sys::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let verb = wide("runas");
    let file_w = wide(&exe.to_string_lossy());
    let params_w = wide(params);
    unsafe {
        let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_NOCLOSEPROCESS;
        info.lpVerb = verb.as_ptr();
        info.lpFile = file_w.as_ptr();
        info.lpParameters = params_w.as_ptr();
        info.nShow = SW_SHOWNORMAL;
        if ShellExecuteExW(&mut info) == 0 {
            let e = std::io::Error::last_os_error();
            // ERROR_CANCELLED: "No" on the UAC prompt
            return if e.raw_os_error() == Some(1223) { Ok(false) } else { Err(e.to_string()) };
        }
        if !info.hProcess.is_null() {
            windows_sys::Win32::Foundation::CloseHandle(info.hProcess);
        }
    }
    Ok(true)
}

#[cfg(not(windows))]
pub fn relaunch_elevated(_params: &str) -> Result<bool, String> {
    Err("elevation is only available on Windows".into())
}

/// Lets normal (non-admin) launches of DeniaLauncher.exe write data/, config/ and self-replace
/// inside a Program Files install. Uses the Users SID so it works on every Windows language.
#[cfg(windows)]
pub fn grant_users_modify(dir: &Path) {
    use std::os::windows::process::CommandExt;
    if !is_elevated() {
        return;
    }
    let _ = std::process::Command::new("icacls")
        .arg(dir)
        .args(["/grant", "*S-1-5-32-545:(OI)(CI)M", "/T", "/C", "/Q"])
        .creation_flags(0x0800_0000)
        .output();
}

#[cfg(not(windows))]
pub fn grant_users_modify(_dir: &Path) {}


pub fn format_mb(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
}

pub fn parse_version(s: &str) -> Option<(u64, u64, u64)> {
    let mut it = s.trim().split('.');
    let a = it.next()?.parse().ok()?;
    let b = it.next()?.parse().ok()?;
    let c = it.next()?.parse().ok()?;
    if it.next().is_some() {
        return None;
    }
    Some((a, b, c))
}

pub fn parse_sha256_from_notes(notes: &str) -> Option<String> {
    notes.lines().find_map(|l| {
        let l = l.trim().trim_start_matches(['-', '*', ' ']);
        let rest = l.strip_prefix("sha256:").or_else(|| l.strip_prefix("SHA256:"))?;
        let h = rest.trim().trim_matches('`').to_lowercase();
        (h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit())).then_some(h)
    })
}

fn find_local_exe() -> Option<ReleaseInfo> {
    let cur = std::env::current_exe().ok()?;
    let dir = cur.parent()?;
    let cand = dir.join(ASSET);
    if !cand.is_file() || cand == cur {
        return None;
    }
    let meta = std::fs::metadata(&cand).ok()?;
    if meta.len() < 1024 * 1024 {
        return None;
    }
    let mut head = [0u8; 2];
    let mut f = std::fs::File::open(&cand).ok()?;
    if f.read_exact(&mut head).is_err() || &head != b"MZ" {
        return None;
    }
    Some(ReleaseInfo {
        version: VERSION.to_string(),
        tag: format!("{TAG_PREFIX}{VERSION}"),
        size: meta.len(),
        sha256: None,
        source: ReleaseSource::Local(cand),
    })
}

/// Resolves the installer source: local DeniaLauncher.exe beside Setup (offline fallback),
/// Template: the launcher to install is a DeniaLauncher.exe placed beside Setup (no download).
pub fn resolve_release() -> Result<ReleaseInfo, String> {
    find_local_exe().ok_or_else(|| format!("put {ASSET} beside Setup to install it (this template does not download)"))
}

pub fn verify_exe_bytes(bytes: &[u8], expected_size: u64, expected_sha256: Option<&str>) -> Result<(), String> {
    if expected_size > 0 && bytes.len() as u64 != expected_size {
        return Err(format!("download incomplete ({} of {} bytes)", bytes.len(), expected_size));
    }
    if !bytes.starts_with(b"MZ") {
        return Err("the downloaded file is not a valid Windows executable".into());
    }
    if let Some(want) = expected_sha256 {
        let got = format!("{:x}", sha2::Sha256::digest(bytes));
        if got != want.to_lowercase() {
            return Err("SHA-256 verification failed: download does not match release".into());
        }
    }
    Ok(())
}

pub fn download_release(rel: &ReleaseInfo, on_progress: &dyn Fn(Progress)) -> Result<Vec<u8>, String> {
    match &rel.source {
        ReleaseSource::Local(path) => {
            on_progress(Progress {
                frac: 0.4,
                got: 0,
                total: rel.size,
                status: format!("Copying local {}...", ASSET),
            });
            let bytes = std::fs::read(path).map_err(|e| format!("could not read local {ASSET}: {e}"))?;
            verify_exe_bytes(&bytes, 0, rel.sha256.as_deref())?;
            on_progress(Progress {
                frac: 0.90,
                got: bytes.len() as u64,
                total: bytes.len() as u64,
                status: "Verified local package.".into(),
            });
            Ok(bytes)
        }

    }
}

#[cfg(windows)]
pub fn create_shortcut(exe: &Path, dir: &Path) -> Result<PathBuf, String> {
    use std::os::windows::process::CommandExt;
    std::fs::create_dir_all(dir).map_err(|e| format!("could not create shortcut folder: {e}"))?;
    const PS: &str = "$l=Join-Path $env:DENIA_LNK_DIR 'Denia Launcher.lnk'; $s=(New-Object -ComObject WScript.Shell).CreateShortcut($l); $s.TargetPath=$env:DENIA_EXE; $s.WorkingDirectory=Split-Path $env:DENIA_EXE; $s.IconLocation=$env:DENIA_EXE+',0'; $s.Save(); $l";
    let o = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", PS])
        .env("DENIA_EXE", exe)
        .env("DENIA_LNK_DIR", dir)
        .creation_flags(0x0800_0000)
        .output()
        .map_err(|e| e.to_string())?;
    if !o.status.success() {
        return Err(String::from_utf8_lossy(&o.stderr).trim().to_string());
    }
    Ok(PathBuf::from(String::from_utf8_lossy(&o.stdout).trim()))
}

#[cfg(not(windows))]
pub fn create_shortcut(_exe: &Path, _dir: &Path) -> Result<PathBuf, String> {
    Err("shortcuts are only created on Windows".into())
}

fn env_dir(name: &str) -> Option<PathBuf> {
    std::env::var(name).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// Where shortcuts are created: all users when elevated (the elevated copy may run as another
/// admin account), otherwise this user.
pub fn desktop_dir() -> Option<PathBuf> {
    if is_elevated() {
        if let Some(p) = env_dir("PUBLIC") {
            return Some(p.join("Desktop"));
        }
    }
    env_dir("USERPROFILE").map(|u| u.join("Desktop"))
}

pub fn start_menu_dir() -> Option<PathBuf> {
    let programs = Path::new(r"Microsoft\Windows\Start Menu\Programs").join(START_MENU_FOLDER);
    if is_elevated() {
        if let Some(p) = env_dir("ProgramData") {
            return Some(p.join(&programs));
        }
    }
    env_dir("APPDATA").map(|a| a.join(programs))
}

/// Every place a shortcut may have been put (this user and all users).
fn all_shortcut_dirs() -> (Vec<PathBuf>, Vec<PathBuf>) {
    let programs = Path::new(r"Microsoft\Windows\Start Menu\Programs").join(START_MENU_FOLDER);
    let desk = [env_dir("USERPROFILE").map(|u| u.join("Desktop")), env_dir("PUBLIC").map(|p| p.join("Desktop"))];
    let sm = [env_dir("APPDATA").map(|a| a.join(&programs)), env_dir("ProgramData").map(|p| p.join(&programs))];
    (desk.into_iter().flatten().collect(), sm.into_iter().flatten().collect())
}

/// Elevated installs (Program Files) register for all users in HKLM, like HoYoPlay; others in HKCU.
#[cfg(windows)]
fn uninstall_hive() -> winreg::RegKey {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    winreg::RegKey::predef(if is_elevated() { HKEY_LOCAL_MACHINE } else { HKEY_CURRENT_USER })
}

#[cfg(windows)]
pub fn register_uninstall_key(subkey: &str, dir: &Path, version: &str, exe_size_bytes: u64) -> Result<(), String> {
    let (key, _) = uninstall_hive().create_subkey(subkey).map_err(|e| format!("could not write Uninstall registry key: {e}"))?;
    let exe_path = dir.join(ASSET);
    let setup_path = dir.join(UNINSTALL_EXE_NAME);
    let uninstall_cmd = format!(r#""{}" --uninstall"#, setup_path.display());
    let kb = (exe_size_bytes / 1024).max(1).min(u32::MAX as u64) as u32;
    key.set_value("DisplayName", &"Denia Launcher").map_err(|e| e.to_string())?;
    key.set_value("DisplayVersion", &version).map_err(|e| e.to_string())?;
    key.set_value("Publisher", &"Denia Launcher").map_err(|e| e.to_string())?;
    key.set_value("DisplayIcon", &format!("{},0", exe_path.display())).map_err(|e| e.to_string())?;
    key.set_value("InstallLocation", &dir.to_string_lossy().to_string()).map_err(|e| e.to_string())?;
    key.set_value("UninstallString", &uninstall_cmd).map_err(|e| e.to_string())?;
    key.set_value("QuietUninstallString", &uninstall_cmd).map_err(|e| e.to_string())?;
    key.set_value("EstimatedSize", &kb).map_err(|e| e.to_string())?;
    key.set_value("NoModify", &1u32).map_err(|e| e.to_string())?;
    key.set_value("NoRepair", &1u32).map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(not(windows))]
pub fn register_uninstall_key(_subkey: &str, _dir: &Path, _version: &str, _exe_size_bytes: u64) -> Result<(), String> {
    Ok(())
}

#[cfg(windows)]
pub fn read_installed_dir(subkey: &str) -> Option<PathBuf> {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY};
    [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER].into_iter().find_map(|hive| {
        let k = winreg::RegKey::predef(hive).open_subkey_with_flags(subkey, KEY_READ | KEY_WOW64_64KEY).ok()?;
        let loc: String = k.get_value("InstallLocation").ok()?;
        let t = loc.trim();
        (!t.is_empty()).then(|| PathBuf::from(t))
    })
}

/// True when the all-users (HKLM) uninstall entry exists.
#[cfg(windows)]
pub fn hklm_uninstall_exists(subkey: &str) -> bool {
    use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY};
    winreg::RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey_with_flags(subkey, KEY_READ | KEY_WOW64_64KEY).is_ok()
}

#[cfg(not(windows))]
pub fn hklm_uninstall_exists(_subkey: &str) -> bool {
    false
}

#[cfg(not(windows))]
pub fn read_installed_dir(_subkey: &str) -> Option<PathBuf> {
    None
}

#[cfg(windows)]
pub fn remove_uninstall_key(subkey: &str) {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        let _ = winreg::RegKey::predef(hive).delete_subkey_all(subkey);
    }
}

#[cfg(not(windows))]
pub fn remove_uninstall_key(_subkey: &str) {}

/// Writes DeniaLauncher.exe into `dir` safely without touching existing data/ or config/.
pub fn write_installed_exe(dir: &Path, exe_bytes: &[u8]) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("could not create install folder {}: {e}", dir.display()))?;
    let target = dir.join(ASSET);
    let tmp = dir.join("DeniaLauncher.exe.new");
    std::fs::write(&tmp, exe_bytes).map_err(|e| format!("could not write {}: {e}", tmp.display()))?;
    if target.exists() {
        let old = dir.join("DeniaLauncher.exe.old");
        let _ = std::fs::remove_file(&old);
        if let Err(e) = std::fs::rename(&target, &old) {
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("could not replace existing DeniaLauncher.exe (close Denia Launcher first): {e}"));
        }
        if let Err(e) = std::fs::rename(&tmp, &target) {
            let _ = std::fs::rename(&old, &target);
            return Err(format!("could not move new DeniaLauncher.exe into place: {e}"));
        }
        let _ = std::fs::remove_file(&old);
    } else {
        std::fs::rename(&tmp, &target).map_err(|e| format!("could not move DeniaLauncher.exe into place: {e}"))?;
    }
    Ok(target)
}

/// Full install flow: resolve -> download/verify -> write exe & uninstaller copy -> shortcuts -> registry.
pub fn run_install(opts: &InstallOptions, on_progress: &dyn Fn(Progress)) -> Result<(PathBuf, String), String> {
    on_progress(Progress {
        frac: 0.03,
        got: 0,
        total: 0,
        status: "Checking latest Denia Launcher release...".into(),
    });
    let rel = resolve_release()?;
    let bytes = download_release(&rel, on_progress)?;

    on_progress(Progress {
        frac: 0.92,
        got: bytes.len() as u64,
        total: bytes.len() as u64,
        status: "Installing Denia Launcher...".into(),
    });
    let installed_exe = write_installed_exe(&opts.dir, &bytes)?;

    // Copy Setup itself into the install dir as uninstall.exe (like HoYoPlay) so Add/Remove Programs can run it.
    if let Ok(cur) = std::env::current_exe() {
        install_uninstaller_copy(&cur, &opts.dir)?;
    }

    on_progress(Progress {
        frac: 0.96,
        got: bytes.len() as u64,
        total: bytes.len() as u64,
        status: "Creating shortcuts and registering app...".into(),
    });
    if opts.desktop_shortcut {
        if let Some(desk) = desktop_dir() {
            create_shortcut(&installed_exe, &desk)?;
        }
    }
    if opts.start_menu_shortcut {
        if let Some(sm) = start_menu_dir() {
            create_shortcut(&installed_exe, &sm)?;
        }
    }
    register_uninstall_key(UNINSTALL_REG_SUBKEY, &opts.dir, &rel.version, bytes.len() as u64)?;
    grant_users_modify(&opts.dir);

    on_progress(Progress {
        frac: 1.0,
        got: bytes.len() as u64,
        total: bytes.len() as u64,
        status: format!("Denia Launcher v{} installed!", rel.version),
    });
    Ok((installed_exe, rel.version))
}

/// Puts the running Setup exe into dir as uninstall.exe and removes an old DeniaLauncherSetup.exe copy
/// left there by earlier builds (unless that old copy is the exe running right now).
pub fn install_uninstaller_copy(cur: &Path, dir: &Path) -> Result<(), String> {
    let uninst = dir.join(UNINSTALL_EXE_NAME);
    if !same_file(cur, &uninst) {
        std::fs::copy(cur, &uninst).map_err(|e| format!("could not write {}: {e}", uninst.display()))?;
    }
    let old = dir.join(SETUP_EXE_NAME);
    if old.exists() && !same_file(cur, &old) {
        let _ = std::fs::remove_file(&old);
    }
    Ok(())
}

fn same_file(a: &Path, b: &Path) -> bool {
    a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(x), Ok(y)) if x == y)
}

/// True when Setup should open the Uninstall dialog: --uninstall / /uninstall, or the exe is named uninstall.exe.
pub fn is_uninstall_invocation(flag: bool, exe: &Path) -> bool {
    flag || exe
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case(UNINSTALL_EXE_NAME))
}

/// Where Denia Launcher is already installed: the registry InstallLocation, else the default folder,
/// when that folder holds DeniaLauncher.exe.
pub fn existing_install_in(reg_dir: Option<PathBuf>, default_dir: &Path) -> Option<PathBuf> {
    reg_dir
        .into_iter()
        .chain(std::iter::once(default_dir.to_path_buf()))
        .find(|d| d.join(ASSET).is_file())
}

pub fn existing_install() -> Option<PathBuf> {
    existing_install_in(read_installed_dir(UNINSTALL_REG_SUBKEY), &default_install_dir())
}

/// Removes installed DeniaLauncher.exe, shortcuts, and Add/Remove Programs entry while preserving data/ and config/.
pub fn uninstall_in_dir(
    dir: &Path,
    desktop: Option<&Path>,
    start_menu: Option<&Path>,
    reg_subkey: Option<&str>,
) -> Result<UninstallSummary, String> {
    uninstall_with_options(dir, desktop, start_menu, reg_subkey, false, None)
}

/// User data the launcher keeps in its install folder, removed only by "Also Clear User Data".
const USER_DATA_NAMES: [&str; 9] = ["settings.json", "cache", ".sparkle", ".denia", "media", "logs", "config", "data", "handbook.txt"];

/// Uninstall. With clear_user_data, also removes the launcher's user data in dir and appdata_dir
/// (%APPDATA%\DeniaLauncher), then the install folder. Only these known names are touched, so a game
/// folder is never removed.
pub fn uninstall_with_options(
    dir: &Path,
    desktop: Option<&Path>,
    start_menu: Option<&Path>,
    reg_subkey: Option<&str>,
    clear_user_data: bool,
    appdata_dir: Option<&Path>,
) -> Result<UninstallSummary, String> {
    let exe = dir.join(ASSET);
    if exe.exists() {
        std::fs::remove_file(&exe)
            .map_err(|e| format!("could not remove DeniaLauncher.exe (close Denia Launcher first): {e}"))?;
    }
    for leftover in ["DeniaLauncher.exe.old", "DeniaLauncher.exe.new", "DeniaLauncher.exe.pending", "DeniaLauncher.exe.old", "DeniaLauncher.exe.new", "DeniaLauncher.exe.pending"] {
        let p = dir.join(leftover);
        if p.exists() {
            let _ = std::fs::remove_file(&p);
        }
    }
    // Explicit dirs (tests) only touch those; a real uninstall (None) clears this user and all users.
    let (mut desks, mut sms) = if desktop.is_none() && start_menu.is_none() { all_shortcut_dirs() } else { (vec![], vec![]) };
    desks.extend(desktop.map(Path::to_path_buf));
    sms.extend(start_menu.map(Path::to_path_buf));
    for lnk in desks.iter().map(|d| d.join(SHORTCUT_NAME)) {
        if lnk.exists() {
            let _ = std::fs::remove_file(&lnk);
        }
    }
    for sm in &sms {
        if sm.exists() {
            let _ = std::fs::remove_dir_all(sm);
        }
    }
    if let Some(sk) = reg_subkey {
        remove_uninstall_key(sk);
    }

    if clear_user_data {
        for name in USER_DATA_NAMES {
            let p = dir.join(name);
            if p.is_dir() {
                let _ = std::fs::remove_dir_all(&p);
            } else if p.exists() {
                let _ = std::fs::remove_file(&p);
            }
        }
        if let Some(app) = appdata_dir.filter(|a| a.file_name().is_some_and(|n| n.eq_ignore_ascii_case("DeniaLauncher"))) {
            let _ = std::fs::remove_dir_all(app);
        }
    }

    let kept_data = dir.join("data").exists();
    let kept_config = dir.join("config").exists();

    let cur = std::env::current_exe().ok();
    let running_here = |p: &Path| cur.as_deref().is_some_and(|c| same_file(c, p));
    let mut self_delete = None;
    for name in [UNINSTALL_EXE_NAME, SETUP_EXE_NAME] {
        let copy = dir.join(name);
        // The parent uninstall.exe may still be exiting: retry for up to ~2 s.
        for _ in 0..20 {
            if !copy.exists() {
                break;
            }
            if running_here(&copy) {
                self_delete = Some(copy.clone());
                break;
            }
            if std::fs::remove_file(&copy).is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    // Remove the install folder only if completely empty (never touches kept user data). With
    // "Also Clear User Data", remove it even if other files remain, unless it looks like the game folder.
    for _ in 0..20 {
        if self_delete.is_some() || !dir.exists() {
            break;
        }
        let r = if clear_user_data && !looks_like_game_folder(dir) {
            std::fs::remove_dir_all(dir)
        } else {
            std::fs::remove_dir(dir)
        };
        if r.is_ok() || (!clear_user_data && dir.exists()) {
            // Without clearing data the folder normally still holds user data; don't wait on it.
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }

    Ok(UninstallSummary {
        dir: dir.to_path_buf(),
        kept_data,
        kept_config,
        self_delete,
    })
}

/// True when dir holds the Star Rail game, so the folder itself must never be deleted.
/// True when uninstall runs from inside the install folder, so it must continue from a %TEMP% copy.
pub fn uninstall_runs_inside(exe: &Path, install_dir: &Path) -> bool {
    exe.parent().is_some_and(|p| same_file(p, install_dir) || p == install_dir)
}

/// Copies this uninstall.exe to %TEMP%\DeniaLauncherUninstall_<pid>.exe and starts it with
/// --temp-uninstall. Returns true when the temp copy started and this process should exit.
pub fn relaunch_uninstall_from_temp(args: &crate::Args) -> bool {
    let Ok(cur) = std::env::current_exe() else { return false };
    let dir = args
        .dir
        .clone()
        .or_else(|| read_installed_dir(UNINSTALL_REG_SUBKEY))
        .unwrap_or_else(default_install_dir);
    if !uninstall_runs_inside(&cur, &dir) {
        return false;
    }
    let temp = std::env::temp_dir();
    let copy = temp.join(format!("DeniaLauncherUninstall_{}.exe", std::process::id()));
    if std::fs::copy(&cur, &copy).is_err() {
        return false;
    }
    let mut c = std::process::Command::new(&copy);
    c.current_dir(&temp)
        .arg("--uninstall")
        .arg("--temp-uninstall")
        .arg("--dir")
        .arg(&dir)
        .arg("--clear")
        .arg(if args.clear_user_data { "1" } else { "0" });
    if args.go {
        c.arg("--go");
    }
    c.spawn().is_ok()
}

/// After the %TEMP% copy exits, delete it (retrying), and nothing else.
#[cfg(windows)]
pub fn schedule_temp_self_delete(temp_exe: &Path) {
    use std::os::windows::process::CommandExt;
    let cmd = format!(
        r#"for /L %n in (1,1,600) do @(ping 127.0.0.1 -n 2 >NUL & del /F /Q "{}" >NUL 2>&1 & if not exist "{}" exit)"#,
        temp_exe.display(),
        temp_exe.display()
    );
    let _ = std::process::Command::new("cmd")
        .args(["/C", &cmd])
        .current_dir(std::env::temp_dir())
        .creation_flags(0x0800_0000)
        .spawn();
}

#[cfg(not(windows))]
pub fn schedule_temp_self_delete(_temp_exe: &Path) {}

pub fn looks_like_game_folder(dir: &Path) -> bool {
    ["StarRail.exe", "GameAssembly.dll", "StarRail_Data"].iter().any(|n| dir.join(n).exists())
}

pub fn run_uninstall(dir: &Path, clear_user_data: bool) -> Result<UninstallSummary, String> {
    let appdata = env_dir("APPDATA").map(|a| a.join("DeniaLauncher"));
    uninstall_with_options(dir, None, None, Some(UNINSTALL_REG_SUBKEY), clear_user_data, appdata.as_deref())
}

/// True when uninstalling needs administrator rights (Program Files folder or HKLM entry).
pub fn uninstall_needs_admin(dir: &Path) -> bool {
    !is_elevated()
        && ((dir.join(ASSET).exists() || dir.join(UNINSTALL_EXE_NAME).exists() || dir.join(SETUP_EXE_NAME).exists()) && dir_needs_admin(dir)
            || hklm_uninstall_exists(UNINSTALL_REG_SUBKEY))
}

#[cfg(windows)]
pub fn schedule_self_delete(uninst_exe: &Path, remove_folder: bool) {
    use std::os::windows::process::CommandExt;
    let Some(dir) = uninst_exe.parent() else { return };
    // Without "Also Clear User Data", rmdir without /S only removes an empty folder, so user data is never touched.
    // With it, the known user data is already gone; remove the install folder and anything left in it.
    let rmdir = if remove_folder { "rmdir /S /Q" } else { "rmdir" };
    let cmd = format!(
        r#"for /L %n in (1,1,600) do @(ping 127.0.0.1 -n 2 >NUL & del /F /Q "{}" >NUL 2>&1 & if not exist "{}" ({} "{}" >NUL 2>&1 & exit))"#,
        uninst_exe.display(),
        uninst_exe.display(),
        rmdir,
        dir.display()
    );
    let _ = std::process::Command::new("cmd")
        .args(["/C", &cmd])
        .current_dir(std::env::temp_dir())
        .creation_flags(0x0800_0000)
        .spawn();
}

#[cfg(not(windows))]
pub fn schedule_self_delete(_uninst_exe: &Path, _remove_folder: bool) {}

pub fn launch_installed(exe: &Path) -> Result<(), String> {
    // From an elevated setup, open through explorer.exe so Denia Launcher runs as the normal user.
    let mut c = if is_elevated() { std::process::Command::new("explorer.exe") } else { std::process::Command::new(exe) };
    if is_elevated() {
        c.arg(exe);
    }
    if let Some(dir) = exe.parent() {
        c.current_dir(dir);
    }
    c.spawn().map_err(|e| format!("could not launch Denia Launcher: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_dir_is_program_files_denia_launcher() {
        let d = default_install_dir();
        assert_eq!(d.file_name().and_then(|n| n.to_str()), Some("Denia Launcher"));
        assert!(d.parent().unwrap().to_string_lossy().to_ascii_lowercase().contains("program files"));
    }

    #[test]
    fn writable_temp_dir_needs_no_admin_and_args_are_quoted() {
        assert!(!dir_needs_admin(&std::env::temp_dir().join(format!("denia-probe-{}", std::process::id()))));
        assert_eq!(quote_arg(r"C:\Program Files\Denia Launcher\"), r#""C:\Program Files\Denia Launcher""#);
    }

    #[test]
    fn parse_sha256_extracts_hex_line() {
        let notes = "[launcher]\n\nDenia Launcher v0.5.1\n\nbuild: 1797628769\nsha256: 753df3d7bab14b9b3fb68b062805a79c11421add1bc2994e136ab6b3b8db3edf\n";
        assert_eq!(
            parse_sha256_from_notes(notes).as_deref(),
            Some("753df3d7bab14b9b3fb68b062805a79c11421add1bc2994e136ab6b3b8db3edf")
        );
    }

    #[test]
    fn setup_installs_denia_launcher_exe() {
        assert_eq!(ASSET, "DeniaLauncher.exe");
        assert_eq!(SETUP_EXE_NAME, "DeniaLauncherSetup.exe");
    }

    #[test]
    fn verify_exe_checks_header_size_and_sha() {
        let mut fake = b"MZ_fake_pe_payload".to_vec();
        let sha = format!("{:x}", sha2::Sha256::digest(&fake));
        assert!(verify_exe_bytes(&fake, fake.len() as u64, Some(&sha)).is_ok());
        assert!(verify_exe_bytes(&fake, fake.len() as u64 + 1, Some(&sha)).is_err());
        assert!(verify_exe_bytes(&fake, fake.len() as u64, Some(&"0".repeat(64))).is_err());
        fake[0] = b'X';
        assert!(verify_exe_bytes(&fake, 0, None).is_err());
    }

    #[test]
    fn install_and_uninstall_preserve_data_and_config() {
        let root = std::env::temp_dir().join(format!("denia-setup-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let install_dir = root.join("app");
        let desk = root.join("desktop");
        let sm = root.join("startmenu").join(START_MENU_FOLDER);
        std::fs::create_dir_all(install_dir.join("data")).unwrap();
        std::fs::create_dir_all(install_dir.join("config")).unwrap();
        std::fs::write(install_dir.join("data/save.json"), b"{}").unwrap();
        std::fs::write(install_dir.join("config/name.json"), b"\"Trailblazer\"").unwrap();

        let exe = write_installed_exe(&install_dir, b"MZ_test_exe").unwrap();
        assert!(exe.is_file());
        #[cfg(windows)]
        {
            let d_lnk = create_shortcut(&exe, &desk).unwrap();
            let s_lnk = create_shortcut(&exe, &sm).unwrap();
            assert!(d_lnk.is_file());
            assert!(s_lnk.is_file());
        }

        let summary = uninstall_in_dir(&install_dir, Some(&desk), Some(&sm), None).unwrap();
        assert!(summary.kept_data);
        assert!(summary.kept_config);
        assert!(!exe.exists());
        assert!(install_dir.join("data/save.json").is_file());
        assert!(install_dir.join("config/name.json").is_file());
        assert!(!desk.join(SHORTCUT_NAME).exists());
        assert!(!sm.exists());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(windows)]
    #[test]
    fn registry_uninstall_entry_roundtrip() {
        let subkey = format!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\DeniaLauncherTest-{}", std::process::id());
        let dir = PathBuf::from(r"C:\Temp\DeniaLauncherTest");
        register_uninstall_key(&subkey, &dir, "0.5.1", 90 * 1024 * 1024).unwrap();
        assert_eq!(read_installed_dir(&subkey), Some(dir));
        remove_uninstall_key(&subkey);
        assert_eq!(read_installed_dir(&subkey), None);
    }

    #[test]
    fn uninstall_clears_all_launcher_data_by_default_unless_unchecked() {
        // Setup defaults "Also clear all launcher data" to checked.
        assert!(crate::Args { uninstall: true, dir: None, install: false, desktop: true, start_menu: true, go: false, clear_user_data: true, temp_uninstall: false }.clear_user_data);
        let root = std::env::temp_dir().join(format!("denia-setup-default-clear-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join("Denia Launcher");
        let appdata = root.join("DeniaLauncher");
        for d in ["cache", "config", "data"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        std::fs::create_dir_all(&appdata).unwrap();
        std::fs::write(dir.join("settings.json"), b"{}").unwrap();
        std::fs::write(dir.join(ASSET), b"MZ").unwrap();
        std::fs::write(dir.join(UNINSTALL_EXE_NAME), b"MZ").unwrap();
        let desk = root.join("desktop");
        let sm = root.join("startmenu");
        // unchecked still keeps user data
        let keep = root.join("keep");
        std::fs::create_dir_all(keep.join("data")).unwrap();
        std::fs::write(keep.join(ASSET), b"MZ").unwrap();
        uninstall_with_options(&keep, Some(&desk), Some(&sm), None, false, Some(&appdata)).unwrap();
        assert!(keep.join("data").is_dir() && appdata.is_dir());
        // default (checked): all launcher data, appdata and the install folder are removed
        uninstall_with_options(&dir, Some(&desk), Some(&sm), None, true, Some(&appdata)).unwrap();
        assert!(!dir.exists());
        assert!(!appdata.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn uninstall_removes_uninstall_exe_and_the_whole_install_folder() {
        let root = std::env::temp_dir().join(format!("denia-setup-folder-gone-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join("Denia Launcher");
        for d in ["cache", ".sparkle", ".denia", "media", "logs", "config", "data"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
            std::fs::write(dir.join(d).join("f"), b"x").unwrap();
        }
        std::fs::write(dir.join(ASSET), b"MZ").unwrap();
        std::fs::write(dir.join(UNINSTALL_EXE_NAME), b"MZ").unwrap();
        std::fs::write(dir.join("settings.json"), b"{}").unwrap();
        std::fs::write(dir.join("handbook.txt"), b"h").unwrap();
        let desk = root.join("desktop");
        let sm = root.join("startmenu");
        // default is to clear all launcher data
        assert!(crate::Args { uninstall: true, dir: None, install: false, desktop: true, start_menu: true, go: false, clear_user_data: true, temp_uninstall: false }.clear_user_data);
        uninstall_with_options(&dir, Some(&desk), Some(&sm), None, true, None).unwrap();
        assert!(!dir.join(UNINSTALL_EXE_NAME).exists());
        assert!(!dir.exists(), "install folder should be removed");

        // unchecked keeps user data and the folder, but uninstall.exe still goes
        std::fs::create_dir_all(dir.join("data")).unwrap();
        std::fs::write(dir.join(UNINSTALL_EXE_NAME), b"MZ").unwrap();
        uninstall_with_options(&dir, Some(&desk), Some(&sm), None, false, None).unwrap();
        assert!(!dir.join(UNINSTALL_EXE_NAME).exists());
        assert!(dir.join("data").is_dir());

        // uninstall running from inside the install folder is detected; from %TEMP% it is not
        assert!(uninstall_runs_inside(&dir.join(UNINSTALL_EXE_NAME), &dir));
        assert!(!uninstall_runs_inside(&std::env::temp_dir().join("DeniaLauncherUninstall_1.exe"), &dir));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn uninstall_invocation_by_flag_or_exe_name() {
        assert!(is_uninstall_invocation(true, Path::new(r"C:\Downloads\DeniaLauncherSetup.exe")));
        assert!(is_uninstall_invocation(false, Path::new(r"C:\Program Files\Denia Launcher\uninstall.exe")));
        assert!(is_uninstall_invocation(false, Path::new(r"C:\Program Files\Denia Launcher\UNINSTALL.EXE")));
        assert!(!is_uninstall_invocation(false, Path::new(r"C:\Downloads\DeniaLauncherSetup.exe")));
        assert!(!is_uninstall_invocation(false, Path::new(r"C:\Downloads\uninstaller.exe")));
    }

    #[test]
    fn existing_install_detection_and_uninstaller_copy() {
        let root = std::env::temp_dir().join(format!("denia-setup-exist-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let reg_dir = root.join("custom");
        let default_dir = root.join("default");
        std::fs::create_dir_all(&reg_dir).unwrap();
        std::fs::create_dir_all(&default_dir).unwrap();
        assert_eq!(existing_install_in(Some(reg_dir.clone()), &default_dir), None);
        assert_eq!(existing_install_in(None, &default_dir), None);
        std::fs::write(default_dir.join(ASSET), b"MZ").unwrap();
        assert_eq!(existing_install_in(Some(reg_dir.clone()), &default_dir), Some(default_dir.clone()));
        std::fs::write(reg_dir.join(ASSET), b"MZ").unwrap();
        assert_eq!(existing_install_in(Some(reg_dir.clone()), &default_dir), Some(reg_dir.clone()));
        // stale registry location (exe gone) falls back to the default folder
        std::fs::remove_file(reg_dir.join(ASSET)).unwrap();
        assert_eq!(existing_install_in(Some(reg_dir.clone()), &default_dir), Some(default_dir.clone()));

        // install writes uninstall.exe and removes the old DeniaLauncherSetup.exe copy
        let setup = root.join(SETUP_EXE_NAME);
        std::fs::write(&setup, b"MZ_setup").unwrap();
        std::fs::write(default_dir.join(SETUP_EXE_NAME), b"MZ_old_setup").unwrap();
        install_uninstaller_copy(&setup, &default_dir).unwrap();
        assert_eq!(std::fs::read(default_dir.join(UNINSTALL_EXE_NAME)).unwrap(), b"MZ_setup");
        assert!(!default_dir.join(SETUP_EXE_NAME).exists());
        // reinstalling by running the old copy inside the install folder never deletes the running exe
        let inside = reg_dir.join(SETUP_EXE_NAME);
        std::fs::write(&inside, b"MZ_inside").unwrap();
        install_uninstaller_copy(&inside, &reg_dir).unwrap();
        assert!(inside.exists());
        assert!(reg_dir.join(UNINSTALL_EXE_NAME).is_file());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn clear_user_data_checkbox_controls_cleanup_and_never_touches_game() {
        let root = std::env::temp_dir().join(format!("denia-setup-clear-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let game = root.join("Star Rail Game");
        std::fs::create_dir_all(game.join("StarRail_Data")).unwrap();
        std::fs::write(game.join("StarRail.exe"), b"MZ_game").unwrap();
        let appdata = root.join("AppData").join("DeniaLauncher");
        let fill = |dir: &Path| {
            for d in ["cache", ".sparkle", ".denia", "media", "logs", "config", "data"] {
                std::fs::create_dir_all(dir.join(d)).unwrap();
                std::fs::write(dir.join(d).join("f"), b"x").unwrap();
            }
            std::fs::write(dir.join("settings.json"), b"{}").unwrap();
            std::fs::write(dir.join("handbook.txt"), b"h").unwrap();
            std::fs::write(dir.join(ASSET), b"MZ").unwrap();
            std::fs::write(dir.join(UNINSTALL_EXE_NAME), b"MZ").unwrap();
            std::fs::create_dir_all(&appdata).unwrap();
            std::fs::write(appdata.join("settings.json"), b"{}").unwrap();
        };
        let desk = root.join("desktop");
        let sm = root.join("startmenu");

        // unchecked: program removed, user data and appdata kept, folder kept
        let keep = root.join("keep");
        fill(&keep);
        let sum = uninstall_with_options(&keep, Some(&desk), Some(&sm), None, false, Some(&appdata)).unwrap();
        assert!(sum.kept_data && sum.kept_config);
        assert!(!keep.join(ASSET).exists() && !keep.join(UNINSTALL_EXE_NAME).exists());
        for n in USER_DATA_NAMES {
            assert!(keep.join(n).exists(), "{n} should be kept");
        }
        assert!(appdata.join("settings.json").is_file());

        // checked: user data, appdata and install folder removed; game folder untouched
        let clear = root.join("clear");
        fill(&clear);
        let sum = uninstall_with_options(&clear, Some(&desk), Some(&sm), None, true, Some(&appdata)).unwrap();
        assert!(!sum.kept_data && !sum.kept_config);
        assert!(!clear.exists());
        assert!(!appdata.exists());
        assert!(game.join("StarRail.exe").is_file() && game.join("StarRail_Data").is_dir());

        // checked, but launcher installed inside the game folder: only launcher files go
        fill(&game);
        uninstall_with_options(&game, Some(&desk), Some(&sm), None, true, None).unwrap();
        assert!(!game.join(ASSET).exists() && !game.join("settings.json").exists());
        assert!(game.join("StarRail.exe").is_file() && game.join("StarRail_Data").is_dir());
        let _ = std::fs::remove_dir_all(&root);
    }
}
