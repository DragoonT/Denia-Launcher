//! Mods (Settings > Mods): the same way XXMI Launcher loads 3DMigoto mods into Honkai: Star Rail,
//! written from scratch (XXMI Launcher is GPL-3.0; nothing of its code is used here).
//!
//! How XXMI does it, and what this does the same:
//!  - Nothing goes into the game folder. The loader lives in the launcher's own folder:
//!    `SRMI\` (d3d11.dll = the XXMI build of 3DMigoto, d3dcompiler_47.dll, d3dx.ini, Core\,
//!    ShaderFixes\, Mods\) and `Packages\XXMI\3dmloader.dll` (the injector).
//!  - At game start `3dmloader.dll` installs a global Windows hook (SetWindowsHookEx, WH_CBT) for
//!    `SRMI\d3d11.dll`; when StarRail.exe creates its window, Windows loads the DLL into it. The
//!    hook is removed again as soon as the DLL is seen inside the game. This runs in a small helper
//!    process (`--mod-hook`, this same exe) so the launcher itself never loads the DLL.
//!  - d3dx.ini (inside SRMI\) is the config. `include_recursive = Mods` loads every .ini below
//!    `SRMI\Mods`; `exclude_recursive = DISABLED*` skips any folder or .ini whose name starts with
//!    DISABLED. A mod is switched off by renaming it to `DISABLED_<name>` and on by removing it.
//!  - The libraries are downloaded on the user's PC from the official GitHub releases (pinned
//!    versions, SHA-256 checked), never bundled into this exe: they are GPL-3.0 software.
//!
//! Everything here is a no-op until the user turns "Use mods" on.

use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
#[allow(unused_imports)]
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

pub const XXMI_VERSION: &str = "1.3.3";
const XXMI_URL: &str = "https://github.com/SpectrumQT/XXMI-Libs-Package/releases/download/v1.3.3/XXMI-PACKAGE-v1.3.3.zip";
const XXMI_SHA: &str = "168561008d456e32f3b0cc4a2505dbd68ad6e2be0019cd40ff79c8e9769b37af";
pub const SRMI_VERSION: &str = "2.4.3";
const SRMI_URL: &str = "https://github.com/SpectrumQT/SRMI-Package/releases/download/v2.4.3/SRMI-TEST-PACKAGE-v2.4.3.zip";
const SRMI_SHA: &str = "71a22e633a88c6b8bb2a154d91e2b91e18d8e8124575fe84e34d816f285f3a3e";
/// The three DLLs inside the XXMI package (also signed by the XXMI author; the signatures were
/// checked against his public key when these hashes were pinned).
const DLL_SHAS: [(&str, &str); 3] = [
    ("3dmloader.dll", "9ceda59fe398659dc804189ccc5e55db64284de7515679a067061e2512bb74cd"),
    ("d3d11.dll", "74a01bc38bbc2f85e4c15b7c22976f5a68ce3686faa2b973ed4e944c7c70976c"),
    ("d3dcompiler_47.dll", "86110ac1986ff0e4f35e1a797a3ede99233c4a5bd12edacc6dd45750e22b4171"),
];

/// Files that are never copied into Mods: a mod is data (.ini, .buf, .ib, .dds, ...), not a program.
const PROGRAM_EXT: [&str; 18] = ["exe", "dll", "bat", "cmd", "com", "scr", "msi", "ps1", "psm1", "vbs", "vbe", "wsf", "lnk", "jar", "hta", "cpl", "reg", "sys"];
const ARCHIVE_EXT: [&str; 3] = ["zip", "7z", "rar"];
const MAX_EXTRACT_BYTES: u64 = 3 * 1024 * 1024 * 1024;

// ---------------------------------------------------------------- layout

/// Where everything lives. `root` is the launcher's folder (beside the exe).
#[derive(Clone, Debug)]
pub struct Layout {
    pub root: PathBuf,
}

impl Layout {
    pub fn current() -> Layout {
        Layout { root: crate::settings::home().dir.clone() }
    }
    pub fn srmi(&self) -> PathBuf {
        self.root.join("SRMI")
    }
    pub fn mods(&self) -> PathBuf {
        self.srmi().join("Mods")
    }
    pub fn shader_fixes(&self) -> PathBuf {
        self.srmi().join("ShaderFixes")
    }
    pub fn d3d11(&self) -> PathBuf {
        self.srmi().join("d3d11.dll")
    }
    pub fn loader_dir(&self) -> PathBuf {
        self.root.join("Packages").join("XXMI")
    }
    pub fn loader_dll(&self) -> PathBuf {
        self.loader_dir().join("3dmloader.dll")
    }
    fn marker(&self) -> PathBuf {
        self.srmi().join(".denia-mods.json")
    }
    fn staging(&self) -> PathBuf {
        self.root.join("Packages").join("staging")
    }

    /// The loader is downloaded, complete and at the versions this launcher pins.
    pub fn installed(&self) -> bool {
        let m = std::fs::read_to_string(self.marker()).ok().and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok());
        let ok = m.is_some_and(|m| m["xxmi"] == XXMI_VERSION && m["srmi"] == SRMI_VERSION);
        ok && self.loader_dll().is_file() && self.d3d11().is_file() && self.srmi().join("d3dcompiler_47.dll").is_file() && self.srmi().join("d3dx.ini").is_file()
    }
}

// ---------------------------------------------------------------- shared state for the UI

#[derive(Clone, Debug, PartialEq)]
pub enum Install {
    Idle,
    Working(String, f32),
    Failed(String),
}

#[derive(Clone, Debug)]
pub enum ImportState {
    Idle,
    Working,
    /// Waiting for the user's answer; `items` and `answers` are re-run with the answer added.
    Ask { items: Vec<PathBuf>, answers: Answers, q: Question },
    Done { ok: bool, text: String },
}

pub struct Shared {
    pub install: Mutex<Install>,
    pub import: Mutex<ImportState>,
}

pub fn shared() -> &'static Shared {
    static S: OnceLock<Shared> = OnceLock::new();
    S.get_or_init(|| Shared { install: Mutex::new(Install::Idle), import: Mutex::new(ImportState::Idle) })
}

/// Downloads the loader if it is missing, on the calling thread. When another thread is already
/// downloading, waits for it. Progress goes to `shared().install`.
pub fn ensure_installed(wake: &dyn Fn(), log: &dyn Fn(String)) -> Result<(), String> {
    let lay = Layout::current();
    let t0 = std::time::Instant::now();
    loop {
        if lay.installed() {
            return Ok(());
        }
        let mut st = shared().install.lock().unwrap();
        if matches!(*st, Install::Working(..)) {
            drop(st);
            if t0.elapsed() > Duration::from_secs(300) {
                return Err("the download is taking too long".into());
            }
            std::thread::sleep(Duration::from_millis(300));
            continue;
        }
        *st = Install::Working("Starting…".into(), 0.0);
        break;
    }
    let r = install(&lay, &|t, f| {
        *shared().install.lock().unwrap() = Install::Working(t, f);
        wake();
    });
    *shared().install.lock().unwrap() = match &r {
        Ok(()) => {
            log(format!("[Mods] Mod loader ready (XXMI libraries v{XXMI_VERSION}, SRMI v{SRMI_VERSION})"));
            Install::Idle
        }
        Err(e) => {
            log(format!("[Mods] Download failed: {e}"));
            Install::Failed(e.clone())
        }
    };
    wake();
    r
}

/// Starts the download in a thread (does nothing when it is already running or done).
pub fn start_install(wake: impl Fn() + Send + 'static, log: impl Fn(String) + Send + 'static) {
    if matches!(*shared().install.lock().unwrap(), Install::Working(..)) || Layout::current().installed() {
        return;
    }
    std::thread::spawn(move || {
        let _ = ensure_installed(&wake, &log);
    });
}

/// Main screen size, written into d3dx.ini like XXMI does.
pub fn screen_size() -> (i32, i32) {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::GetSystemMetrics;
        (GetSystemMetrics(0), GetSystemMetrics(1))
    }
    #[cfg(not(windows))]
    (0, 0)
}

/// Imports in a thread; the result (or a question) lands in `shared().import`.
pub fn start_import(items: Vec<PathBuf>, answers: Answers, wake: impl Fn() + Send + 'static, log: impl Fn(String) + Send + 'static) {
    *shared().import.lock().unwrap() = ImportState::Working;
    std::thread::spawn(move || {
        let lay = Layout::current();
        let st = match import(&lay, &items, &answers) {
            Outcome::Done(r) => {
                let mut text = if r.mods.is_empty() { "Nothing was added.".to_string() } else { format!("Added: {}", r.mods.join(", ")) };
                for n in &r.notes {
                    text.push_str("\n");
                    text.push_str(n);
                }
                log(format!("[Mods] {}", text.replace('\n', " | ")));
                ImportState::Done { ok: !r.mods.is_empty(), text }
            }
            Outcome::Rejected(why) => {
                log(format!("[Mods] Not added: {why}"));
                ImportState::Done { ok: false, text: why }
            }
            Outcome::Ask(q) => ImportState::Ask { items, answers, q },
        };
        *shared().import.lock().unwrap() = st;
        wake();
    });
}

// ---------------------------------------------------------------- download + deploy

fn sha_hex(data: &[u8]) -> String {
    Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

fn download(url: &str, sha: &str, label: &str, base: f32, span: f32, progress: &dyn Fn(String, f32)) -> Result<Vec<u8>, String> {
    let agent = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(15)).timeout_read(Duration::from_secs(60)).user_agent("DeniaLauncher-launcher").build();
    let resp = agent.get(url).call().map_err(|e| format!("{label}: {e}"))?;
    let total: usize = resp.header("Content-Length").and_then(|v| v.parse().ok()).unwrap_or(0);
    let mut r = resp.into_reader();
    let mut data = Vec::with_capacity(total.max(1 << 20));
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = r.read(&mut buf).map_err(|e| format!("{label}: {e}"))?;
        if n == 0 {
            break;
        }
        data.extend_from_slice(&buf[..n]);
        if data.len() > 64 * 1024 * 1024 {
            return Err(format!("{label}: the download is far bigger than expected"));
        }
        let f = if total > 0 { data.len() as f32 / total as f32 } else { 0.5 };
        progress(format!("Downloading {label}…"), base + span * f.min(1.0));
    }
    if sha_hex(&data) != sha {
        return Err(format!("{label}: the download does not match the expected checksum (not installed)"));
    }
    Ok(data)
}

fn write_replace(path: &Path, data: &[u8]) -> Result<(), String> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    let tmp = path.with_extension("denia-tmp");
    std::fs::write(&tmp, data).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("{}: {e} (is the game running with mods?)", path.display())
    })
}

/// Downloads and deploys the XXMI libraries + the SRMI package (HSR importer) into the launcher folder.
pub fn install(lay: &Layout, progress: &dyn Fn(String, f32)) -> Result<(), String> {
    progress("Starting…".into(), 0.0);
    let xxmi = download(XXMI_URL, XXMI_SHA, "XXMI libraries", 0.0, 0.5, progress)?;
    let srmi = download(SRMI_URL, SRMI_SHA, "SRMI package", 0.5, 0.4, progress)?;
    progress("Installing…".into(), 0.92);

    let mut z = zip::ZipArchive::new(std::io::Cursor::new(xxmi)).map_err(|e| format!("XXMI libraries: {e}"))?;
    for (name, sha) in DLL_SHAS {
        let mut f = z.by_name(name).map_err(|_| format!("XXMI libraries: {name} is missing from the package"))?;
        let mut b = Vec::new();
        f.read_to_end(&mut b).map_err(|e| format!("{name}: {e}"))?;
        if sha_hex(&b) != sha {
            return Err(format!("{name} does not match the expected checksum (not installed)"));
        }
        let dest = if name == "3dmloader.dll" { lay.loader_dir().join(name) } else { lay.srmi().join(name) };
        write_replace(&dest, &b)?;
    }

    let mut z = zip::ZipArchive::new(std::io::Cursor::new(srmi)).map_err(|e| format!("SRMI package: {e}"))?;
    for i in 0..z.len() {
        let mut f = z.by_index(i).map_err(|e| format!("SRMI package: {e}"))?;
        let Some(rel) = safe_rel(f.name()) else { continue };
        let dest = lay.srmi().join(&rel);
        if f.is_dir() {
            std::fs::create_dir_all(&dest).map_err(|e| format!("{}: {e}", dest.display()))?;
            continue;
        }
        let low = rel.to_string_lossy().to_lowercase();
        if low.ends_with(".dll") || low.ends_with(".exe") {
            continue; // the libraries come from the XXMI package only
        }
        if low == "d3dx_user.ini" && dest.exists() {
            continue;
        }
        let mut b = Vec::new();
        f.read_to_end(&mut b).map_err(|e| format!("{}: {e}", rel.display()))?;
        write_replace(&dest, &b)?;
    }
    std::fs::create_dir_all(lay.mods()).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(lay.shader_fixes()).map_err(|e| e.to_string())?;
    let marker = format!("{{\"xxmi\":\"{XXMI_VERSION}\",\"srmi\":\"{SRMI_VERSION}\"}}");
    write_replace(&lay.marker(), marker.as_bytes())?;
    progress("Done".into(), 1.0);
    Ok(())
}

/// A zip/archive entry name as a safe relative path (no `..`, no drive, no absolute root).
fn safe_rel(name: &str) -> Option<PathBuf> {
    let mut p = PathBuf::new();
    for c in name.split(['/', '\\']) {
        if c.is_empty() || c == "." {
            continue;
        }
        if c == ".." || c.contains(':') {
            return None;
        }
        p.push(c);
    }
    if p.as_os_str().is_empty() { None } else { Some(p) }
}

// ---------------------------------------------------------------- d3dx.ini

/// Sets `key = value` in `[section]` (replacing every uncommented line for that key, or adding it
/// right after the section header, or adding the section). Keeps the file's own line endings.
pub fn ini_set(text: &str, section: &str, key: &str, value: &str) -> String {
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut out = String::with_capacity(text.len() + 32);
    let mut cur = String::new();
    let mut found = false;
    let mut section_seen = false;
    let mut insert_at: Option<usize> = None; // byte offset in `out` after the wanted section header
    for line in text.split_inclusive('\n') {
        let t = line.trim();
        let line_eol = if line.ends_with("\r\n") { "\r\n" } else if line.ends_with('\n') { "\n" } else { "" };
        if t.starts_with('[') && t.ends_with(']') {
            cur = t[1..t.len() - 1].trim().to_lowercase();
            out.push_str(line);
            if cur == section.to_lowercase() && !section_seen {
                section_seen = true;
                if !line_eol.is_empty() {
                    insert_at = Some(out.len());
                }
            }
            continue;
        }
        if cur == section.to_lowercase() && !t.starts_with(';') {
            if let Some((k, _)) = t.split_once('=') {
                if k.trim().eq_ignore_ascii_case(key) {
                    out.push_str(&format!("{key} = {value}{line_eol}"));
                    found = true;
                    continue;
                }
            }
        }
        out.push_str(line);
    }
    if found {
        return out;
    }
    if let Some(at) = insert_at {
        out.insert_str(at, &format!("{key} = {value}{eol}"));
        return out;
    }
    if !out.is_empty() && !out.ends_with('\n') {
        out.push_str(eol);
    }
    out.push_str(&format!("[{section}]{eol}{key} = {value}{eol}"));
    out
}

/// The d3dx.ini edits XXMI makes for SRMI (Loader, enforced Rendering values, hunting off, screen
/// size). Rewrites the file only when something changed.
pub fn configure_ini(lay: &Layout, target_exe: &str, loader_exe: &str, screen: (i32, i32)) -> Result<bool, String> {
    let path = lay.srmi().join("d3dx.ini");
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut t = text.clone();
    // `dump-frame.txt` beside d3dx.ini: one launch with hunting soft-on so F8 can record
    // buffer hashes. The launcher otherwise forces hunting off, and a dump then has no log.
    // Absent on the next start, so hunting returns to off after that file is removed.
    let dump_frame = lay.srmi().join("dump-frame.txt").is_file();
    let hunting = if dump_frame { "2" } else { "0" };
    let analyse = if dump_frame { "dump_vb dump_ib txt" } else { "dump_rt dump_tex dump_cb dump_vb dump_ib buf txt" };
    for (s, k, v) in [
        ("Loader", "target", target_exe.to_string()),
        ("Loader", "loader", loader_exe.to_string()),
        ("Rendering", "texture_hash", "0".into()),
        ("Rendering", "track_texture_updates", "0".into()),
        ("Rendering", "track_region_hashes", "0".into()),
        ("Rendering", "track_implicit_index_buffers", "1".into()),
        ("Rendering", "allow_buffer_resize", "1".into()),
        ("Hunting", "hunting", hunting.into()),
        ("Hunting", "analyse_options", analyse.into()),
        ("System", "dll_initialization_delay", "0".into()),
        ("Logging", "show_warnings", "0".into()),
    ] {
        t = ini_set(&t, s, k, &v);
    }
    if screen.0 > 0 && screen.1 > 0 {
        t = ini_set(&t, "System", "screen_width", &screen.0.to_string());
        t = ini_set(&t, "System", "screen_height", &screen.1.to_string());
    }
    if t == text {
        return Ok(false);
    }
    std::fs::write(&path, t).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(true)
}

/// Copies of 3DMigoto in the game folder would load twice (XXMI warns about this too).
pub fn game_folder_conflicts(game_exe: &Path) -> Vec<String> {
    let Some(dir) = game_exe.parent() else { return vec![] };
    ["d3d11.dll", "d3dx.ini"].iter().filter(|n| dir.join(n).exists()).map(|n| n.to_string()).collect()
}

// ---------------------------------------------------------------- the mod list

#[derive(Clone, Debug, PartialEq)]
pub struct ModEntry {
    /// Name without any DISABLED prefix.
    pub name: String,
    /// Path below `SRMI\Mods` (with the DISABLED prefix when it has one).
    pub rel: PathBuf,
    pub enabled: bool,
    /// Off because a folder above it is DISABLED_: switch that one instead.
    pub locked: bool,
    /// Shown dimmed after the name: the category folder(s) it sits in.
    pub parent: String,
}

pub fn is_disabled_name(name: &str) -> bool {
    name.to_lowercase().starts_with("disabled")
}

pub fn strip_disabled(name: &str) -> String {
    if !is_disabled_name(name) {
        return name.to_string();
    }
    let rest = &name[8..];
    let r = rest.trim_start_matches(['_', '-', ' ']);
    if r.is_empty() { name.to_string() } else { r.to_string() }
}

fn has_ini(dir: &Path) -> bool {
    std::fs::read_dir(dir).map(|rd| rd.flatten().any(|e| e.path().is_file() && ext_of(&e.path()) == "ini")).unwrap_or(false)
}

fn ext_of(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

fn sorted_children(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir).map(|rd| rd.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    v.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default());
    v
}

/// Every mod below `SRMI\Mods`: a folder that has an .ini directly inside it (3DMigoto's own rule for
/// what gets loaded), or an .ini sitting loose in Mods. Folders without an .ini are categories.
pub fn list(lay: &Layout) -> Vec<ModEntry> {
    let mut out = vec![];
    scan(&lay.mods(), Path::new(""), false, 0, &mut out);
    // by name without the DISABLED_ prefix, so switching a mod does not move it in the list
    out.sort_by_key(|m| (m.parent.to_lowercase(), m.name.to_lowercase()));
    out
}

fn scan(dir: &Path, rel: &Path, inherited: bool, depth: usize, out: &mut Vec<ModEntry>) {
    for p in sorted_children(dir) {
        let Some(fname) = p.file_name().map(|n| n.to_string_lossy().to_string()) else { continue };
        let disabled = is_disabled_name(&fname);
        let r = rel.join(&fname);
        if p.is_dir() {
            if has_ini(&p) {
                out.push(ModEntry { name: strip_disabled(&fname), rel: r, enabled: !(disabled || inherited), locked: inherited, parent: rel.to_string_lossy().to_string() });
            } else if depth < 6 {
                scan(&p, &r, inherited || disabled, depth + 1, out);
            }
        } else if depth == 0 && ext_of(&p) == "ini" {
            let stem = fname.trim_end_matches(".ini").trim_end_matches(".INI").to_string();
            out.push(ModEntry { name: strip_disabled(&stem), rel: r, enabled: !disabled, locked: false, parent: String::new() });
        }
    }
}

/// Switches one mod on or off by renaming it (XXMI's DISABLED_ convention).
pub fn set_enabled(lay: &Layout, rel: &Path, on: bool) -> Result<PathBuf, String> {
    if rel.components().any(|c| !matches!(c, std::path::Component::Normal(_))) {
        return Err("bad mod path".into());
    }
    let from = lay.mods().join(rel);
    if !from.exists() {
        return Err(format!("{} is not there any more", rel.display()));
    }
    let name = from.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    if is_disabled_name(&name) == !on {
        return Ok(rel.to_path_buf());
    }
    let is_file = from.is_file();
    let new_name = if on {
        let s = strip_disabled(&name);
        if is_file && !s.to_lowercase().ends_with(".ini") { format!("{s}.ini") } else { s }
    } else {
        format!("DISABLED_{name}")
    };
    let to = from.with_file_name(&new_name);
    if to.exists() {
        return Err(format!("\"{new_name}\" already exists in the same folder, so \"{name}\" was not renamed"));
    }
    std::fs::rename(&from, &to).map_err(|e| format!("could not rename {name}: {e} (is a file of it open?)"))?;
    Ok(rel.with_file_name(new_name))
}

/// Deletes one mod (its folder, or a loose .ini) from the launcher's own Mods folder, nothing else:
/// the path must stay below `SRMI\Mods`, and a link is never followed.
pub fn remove(lay: &Layout, rel: &Path) -> Result<(), String> {
    if rel.as_os_str().is_empty() || rel.components().any(|c| !matches!(c, std::path::Component::Normal(_))) {
        return Err("bad mod path".into());
    }
    let target = lay.mods().join(rel);
    let meta = std::fs::symlink_metadata(&target).map_err(|_| format!("{} is not there any more", rel.display()))?;
    if meta.file_type().is_symlink() {
        return Err(format!("{} is a link, not a mod folder: left alone", rel.display()));
    }
    let (root, real) = (lay.mods().canonicalize().map_err(|e| e.to_string())?, target.canonicalize().map_err(|e| e.to_string())?);
    if real == root || !real.starts_with(&root) {
        return Err(format!("{} is outside the Mods folder: left alone", rel.display()));
    }
    let r = if meta.is_dir() { std::fs::remove_dir_all(&real) } else { std::fs::remove_file(&real) };
    r.map_err(|e| format!("could not remove {}: {e} (is a file of it open?)", rel.display()))
}

pub fn count_enabled(lay: &Layout) -> (usize, usize) {
    let l = list(lay);
    (l.iter().filter(|m| m.enabled).count(), l.len())
}

// ---------------------------------------------------------------- importing

#[derive(Clone, Debug)]
pub struct Question {
    pub key: String,
    pub text: String,
    pub yes: String,
    pub no: String,
}

pub type Answers = BTreeMap<String, bool>;

#[derive(Debug)]
pub struct Report {
    pub mods: Vec<String>,
    pub notes: Vec<String>,
}

#[derive(Debug)]
pub enum Outcome {
    Done(Report),
    Ask(Question),
    Rejected(String),
}

enum Stop {
    Ask(Question),
    Reject(String),
}

struct Item {
    name: String,
    root: PathBuf,
    removed: Vec<String>,
}

struct Planned {
    name: String,
    dir: PathBuf,
}

struct Cleanup(PathBuf);
impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn is_archive(p: &Path) -> bool {
    p.is_file() && ARCHIVE_EXT.contains(&ext_of(p).as_str())
}

fn clean_name(s: &str) -> String {
    let c: String = s.chars().map(|c| if "<>:\"/\\|?*".contains(c) || c.is_control() { '_' } else { c }).collect();
    let c = c.trim().trim_matches('.').trim().to_string();
    if c.is_empty() { "Mod".into() } else { c }
}

fn ci_child(dir: &Path, name: &str, want_dir: bool) -> Option<PathBuf> {
    sorted_children(dir).into_iter().find(|p| p.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(name)) && p.is_dir() == want_dir)
}

fn copy_filtered(src: &Path, dst: &Path, removed: &mut Vec<String>) -> Result<(), String> {
    std::fs::create_dir_all(dst).map_err(|e| format!("{}: {e}", dst.display()))?;
    for p in sorted_children(src) {
        let Some(n) = p.file_name() else { continue };
        let meta = std::fs::symlink_metadata(&p).map_err(|e| e.to_string())?;
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            copy_filtered(&p, &dst.join(n), removed)?;
        } else if PROGRAM_EXT.contains(&ext_of(&p).as_str()) {
            removed.push(n.to_string_lossy().to_string());
        } else {
            std::fs::copy(&p, dst.join(n)).map_err(|e| format!("{}: {e}", p.display()))?;
        }
    }
    Ok(())
}

fn strip_programs(dir: &Path, removed: &mut Vec<String>) {
    for p in sorted_children(dir) {
        let Ok(meta) = std::fs::symlink_metadata(&p) else { continue };
        if meta.is_dir() {
            strip_programs(&p, removed);
        } else if meta.file_type().is_symlink() || PROGRAM_EXT.contains(&ext_of(&p).as_str()) {
            if let Some(n) = p.file_name() {
                removed.push(n.to_string_lossy().to_string());
            }
            let _ = std::fs::remove_file(&p);
        }
    }
}

fn extract_zip(archive: &Path, dest: &Path, removed: &mut Vec<String>) -> Result<(), String> {
    let f = std::fs::File::open(archive).map_err(|e| format!("{}: {e}", archive.display()))?;
    let mut z = zip::ZipArchive::new(f).map_err(|e| format!("{} is not a readable .zip ({e})", archive.file_name().unwrap_or_default().to_string_lossy()))?;
    let mut total = 0u64;
    for i in 0..z.len() {
        let mut e = z.by_index(i).map_err(|e| format!("{e}"))?;
        let Some(rel) = safe_rel(e.name()) else { continue };
        let out = dest.join(&rel);
        if e.is_dir() {
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            continue;
        }
        if PROGRAM_EXT.contains(&ext_of(&rel).as_str()) {
            removed.push(rel.file_name().unwrap_or_default().to_string_lossy().to_string());
            continue;
        }
        total += e.size();
        if total > MAX_EXTRACT_BYTES {
            return Err("the archive unpacks to more than 3 GB; not added".into());
        }
        if let Some(d) = out.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        let mut w = std::fs::File::create(&out).map_err(|e| format!("{}: {e}", out.display()))?;
        std::io::copy(&mut e, &mut w).map_err(|e| format!("{}: {e}", rel.display()))?;
    }
    Ok(())
}

/// .7z and .rar: Windows 10/11's own tar.exe (libarchive) reads them; no extra program is shipped.
fn extract_with_tar(archive: &Path, dest: &Path, removed: &mut Vec<String>) -> Result<(), String> {
    std::fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    let sys = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows")).join("System32").join("tar.exe");
    let exe = if sys.is_file() { sys } else { PathBuf::from("tar") };
    let mut c = std::process::Command::new(exe);
    c.arg("-xf").arg(archive).arg("-C").arg(dest);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    let o = c.output().map_err(|e| format!("could not start tar: {e}"))?;
    if !o.status.success() {
        let err = String::from_utf8_lossy(&o.stderr);
        return Err(format!("Windows could not unpack this .{} ({}). Unpack it yourself and add the folder instead.", ext_of(archive), err.trim().lines().next().unwrap_or("unknown error")));
    }
    strip_programs(dest, removed);
    Ok(())
}

fn stage_item(stage: &Path, idx: usize, p: &Path) -> Result<Item, Stop> {
    let base = stage.join(idx.to_string());
    let mut removed = vec![];
    let fname = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "Mod".into());
    if p.is_dir() {
        let root = base.join(clean_name(&fname));
        copy_filtered(p, &root, &mut removed).map_err(Stop::Reject)?;
        return Ok(Item { name: clean_name(&fname), root, removed });
    }
    let ext = ext_of(p);
    let stem = clean_name(p.file_stem().map(|s| s.to_string_lossy().to_string()).as_deref().unwrap_or("Mod"));
    let root = base.join(&stem);
    std::fs::create_dir_all(&root).map_err(|e| Stop::Reject(e.to_string()))?;
    let r = if ext == "zip" { extract_zip(p, &root, &mut removed) } else { extract_with_tar(p, &root, &mut removed) };
    r.map_err(|e| Stop::Reject(format!("{fname}: {e}")))?;
    Ok(Item { name: stem, root, removed })
}

fn dir_children(dir: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let all = sorted_children(dir);
    (all.iter().filter(|p| p.is_dir()).cloned().collect(), all.iter().filter(|p| p.is_file()).cloned().collect())
}

fn collect_mod_dirs(dir: &Path, depth: usize, out: &mut Vec<(String, PathBuf)>) {
    if has_ini(dir) {
        out.push((dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), dir.to_path_buf()));
        return;
    }
    if depth >= 6 {
        return;
    }
    for c in sorted_children(dir) {
        if c.is_dir() && !c.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("ShaderFixes")) {
            collect_mod_dirs(&c, depth + 1, out);
        }
    }
}

fn ask(key: String, text: String, yes: &str, no: &str, answers: &Answers) -> Result<bool, Stop> {
    match answers.get(&key) {
        Some(a) => Ok(*a),
        None => Err(Stop::Ask(Question { key, text, yes: yes.into(), no: no.into() })),
    }
}

/// Works out which folders of a staged item are mods (and whether they bring ShaderFixes).
fn analyze(item: &Item, answers: &Answers, mods: &mut Vec<Planned>, shader_dirs: &mut Vec<PathBuf>) -> Result<(), Stop> {
    let mut root = item.root.clone();
    let mut name = item.name.clone();
    // a lone wrapper folder (Mod.zip > Mod\ > files) is not part of the structure
    loop {
        let (dirs, files) = dir_children(&root);
        if files.is_empty() && dirs.len() == 1 {
            let dn = dirs[0].file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            if !dn.eq_ignore_ascii_case("Mods") && !dn.eq_ignore_ascii_case("ShaderFixes") {
                name = clean_name(&dn);
            }
            root = dirs[0].clone();
        } else {
            break;
        }
    }
    let full = item.removed.iter().any(|n| n.eq_ignore_ascii_case("d3d11.dll")) || dir_children(&root).1.iter().any(|f| f.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("d3dx.ini")));
    let mut sf = ci_child(&root, "ShaderFixes", true);
    if full {
        let Some(m) = ci_child(&root, "Mods", true) else {
            return Err(Stop::Reject(format!("{name}: this is a full 3DMigoto package without a Mods folder, so there is nothing to add")));
        };
        let q = format!("\"{name}\" is a full 3DMigoto package: it carries its own d3d11.dll, d3dx.ini and loader. The launcher already has those (and never copies programs), so only what is inside its Mods folder can be added. Add the Mods folder only?");
        if !ask(format!("full:{name}"), q, "Add its Mods folder", "Cancel", answers)? {
            return Err(Stop::Reject(format!("{name}: cancelled")));
        }
        root = m;
    } else if ci_child(&root, "Mods", true).is_some() && !has_ini(&root) {
        // XXMI-style layout (Mods\<mods>, maybe ShaderFixes\): the mods are inside Mods
        root = ci_child(&root, "Mods", true).unwrap();
    }
    if let Some(s) = sf.take() {
        if !sorted_children(&s).is_empty() {
            let q = format!("\"{name}\" comes with a ShaderFixes folder. 3DMigoto only reads shader replacements from the shared ShaderFixes folder (SRMI\\ShaderFixes), which applies to every mod. Copy them there?");
            if ask(format!("shader:{name}"), q, "Copy to ShaderFixes", "Leave them in the mod folder", answers)? {
                shader_dirs.push(s);
            }
        }
    }
    if has_ini(&root) {
        mods.push(Planned { name, dir: root });
        return Ok(());
    }
    let mut found = vec![];
    collect_mod_dirs(&root, 0, &mut found);
    if found.is_empty() {
        return Err(Stop::Reject(format!("{}: no .ini file found, so this is not a 3DMigoto mod (a mod needs its .ini next to its .buf/.ib/.dds files)", item.name)));
    }
    for (n, d) in found {
        mods.push(Planned { name: clean_name(&n), dir: d });
    }
    Ok(())
}

fn existing_names(lay: &Layout) -> HashSet<String> {
    sorted_children(&lay.mods())
        .into_iter()
        .filter(|p| p.is_dir() || ext_of(p) == "ini")
        .filter_map(|p| p.file_name().map(|n| strip_disabled(&n.to_string_lossy()).trim_end_matches(".ini").to_lowercase()))
        .collect()
}

fn move_dir(from: &Path, to: &Path) -> Result<(), String> {
    if std::fs::rename(from, to).is_ok() {
        return Ok(());
    }
    copy_filtered(from, to, &mut vec![])?;
    let _ = std::fs::remove_dir_all(from);
    Ok(())
}

fn copy_new_files(from: &Path, to: &Path, added: &mut usize, kept: &mut usize) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|e| e.to_string())?;
    for p in sorted_children(from) {
        let Some(n) = p.file_name() else { continue };
        let d = to.join(n);
        if p.is_dir() {
            copy_new_files(&p, &d, added, kept)?;
        } else if PROGRAM_EXT.contains(&ext_of(&p).as_str()) {
        } else if d.exists() {
            *kept += 1;
        } else {
            std::fs::copy(&p, &d).map_err(|e| e.to_string())?;
            *added += 1;
        }
    }
    Ok(())
}

/// Files a dropped folder, archive or loose files into `SRMI\Mods`. Nothing is guessed: when the
/// layout is ambiguous the first open question comes back as `Ask`, and the same call is made again
/// with the answer in `answers`. Nothing is written to Mods until every question is answered.
pub fn import(lay: &Layout, items: &[PathBuf], answers: &Answers) -> Outcome {
    if items.is_empty() {
        return Outcome::Rejected("nothing to add".into());
    }
    let stage = lay.staging().join(format!("{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0)));
    let clean = Cleanup(stage.clone());
    let out = match plan_and_commit(lay, &stage, items, answers) {
        Ok(r) => Outcome::Done(r),
        Err(Stop::Ask(q)) => Outcome::Ask(q),
        Err(Stop::Reject(w)) => Outcome::Rejected(w),
    };
    drop(clean);
    let _ = std::fs::remove_dir(lay.staging()); // only when empty
    out
}

fn plan_and_commit(lay: &Layout, stage: &Path, items: &[PathBuf], answers: &Answers) -> Result<Report, Stop> {
    let mut staged: Vec<Item> = vec![];
    let mut loose: Vec<&PathBuf> = vec![];
    for (i, p) in items.iter().enumerate() {
        if !p.exists() {
            return Err(Stop::Reject(format!("{} does not exist", p.display())));
        }
        if p.is_dir() || is_archive(p) {
            staged.push(stage_item(stage, i, p)?);
        } else if p.is_file() {
            loose.push(p);
        }
    }
    if !loose.is_empty() {
        let first_ini = loose.iter().find(|p| ext_of(p) == "ini");
        let Some(ini) = first_ini else {
            let names: Vec<String> = loose.iter().take(3).filter_map(|p| p.file_name().map(|n| n.to_string_lossy().to_string())).collect();
            return Err(Stop::Reject(format!("no .ini among the dropped files ({}): a 3DMigoto mod needs its .ini, and .rar/.7z/.zip files must be dropped as they are", names.join(", "))));
        };
        let name = clean_name(&ini.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default());
        let root = stage.join("loose").join(&name);
        std::fs::create_dir_all(&root).map_err(|e| Stop::Reject(e.to_string()))?;
        let mut removed = vec![];
        for p in &loose {
            if PROGRAM_EXT.contains(&ext_of(p).as_str()) {
                removed.push(p.file_name().unwrap_or_default().to_string_lossy().to_string());
            } else if let Some(n) = p.file_name() {
                std::fs::copy(p, root.join(n)).map_err(|e| Stop::Reject(format!("{}: {e}", p.display())))?;
            }
        }
        staged.push(Item { name, root, removed });
    }

    let mut mods = vec![];
    let mut shader_dirs = vec![];
    let mut notes = vec![];
    for it in &staged {
        analyze(it, answers, &mut mods, &mut shader_dirs)?;
        if !it.removed.is_empty() {
            let mut r = it.removed.clone();
            r.sort();
            r.dedup();
            let shown: Vec<String> = r.iter().take(4).cloned().collect();
            notes.push(format!("Skipped {} program file(s) ({}{}): mods are data files only.", r.len(), shown.join(", "), if r.len() > 4 { ", …" } else { "" }));
        }
    }

    // names: never overwrite a mod that is already there
    let mut taken = existing_names(lay);
    let mut finals: Vec<(String, PathBuf)> = vec![];
    for m in &mods {
        let key = strip_disabled(&m.name).to_lowercase();
        let mut name = m.name.clone();
        if taken.contains(&key) {
            let q = format!("A mod called \"{}\" is already in your Mods folder. Add this one next to it under another name (like \"{}_2\"), or skip it? Some mods only work under their original folder name.", strip_disabled(&m.name), strip_disabled(&m.name));
            if !ask(format!("dup:{}", m.name), q, "Keep both", "Skip it", answers)? {
                notes.push(format!("Skipped {}: already installed.", m.name));
                continue;
            }
            let base = strip_disabled(&m.name);
            let mut n = 2;
            loop {
                let cand = format!("{base}_{n}");
                if !taken.contains(&cand.to_lowercase()) {
                    name = cand;
                    break;
                }
                n += 1;
            }
        }
        taken.insert(strip_disabled(&name).to_lowercase());
        finals.push((name, m.dir.clone()));
    }
    if finals.is_empty() && !notes.is_empty() {
        return Ok(Report { mods: vec![], notes });
    }

    // commit
    std::fs::create_dir_all(lay.mods()).map_err(|e| Stop::Reject(format!("{}: {e}", lay.mods().display())))?;
    for s in &shader_dirs {
        let (mut a, mut k) = (0, 0);
        copy_new_files(s, &lay.shader_fixes(), &mut a, &mut k).map_err(Stop::Reject)?;
        notes.push(format!("ShaderFixes: {a} file(s) copied{}.", if k > 0 { format!(", {k} already there and kept") } else { String::new() }));
    }
    let mut added = vec![];
    for (name, dir) in &finals {
        let dest = lay.mods().join(name);
        move_dir(dir, &dest).map_err(Stop::Reject)?;
        if is_disabled_name(name) {
            notes.push(format!("{name} was added switched off (its name starts with DISABLED)."));
        }
        added.push(name.clone());
    }
    Ok(Report { mods: added, notes })
}

// ---------------------------------------------------------------- loading into the game

/// The helper process the launcher starts right before the game: installs the hook, tells the
/// launcher, waits until 3DMigoto is inside the game (or the time runs out), removes the hook.
/// Args: SRMI dir, 3dmloader.dll, target exe name, seconds, parent pid.
#[cfg(windows)]
pub fn hook_main(args: &[String]) -> i32 {
    use std::ffi::c_void;
    use windows_sys::Win32::Foundation::WAIT_TIMEOUT;
    use windows_sys::Win32::Storage::FileSystem::SYNCHRONIZE;
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject};

    type HookFn = unsafe extern "C" fn(*const u16, *mut *mut c_void, *mut *mut c_void) -> i32;
    type WaitFn = unsafe extern "C" fn(*const u16, *const u16, i32) -> i32;
    type UnhookFn = unsafe extern "C" fn(*mut *mut c_void, *mut *mut c_void) -> i32;
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }
    fn say(s: &str) {
        let mut o = std::io::stdout();
        let _ = writeln!(o, "{s}");
        let _ = o.flush();
    }
    if args.len() < 5 {
        say("ERR usage");
        return 2;
    }
    let (srmi, loader, target) = (PathBuf::from(&args[0]), &args[1], &args[2]);
    let secs: i32 = args[3].parse().unwrap_or(120);
    let ppid: u32 = args[4].parse().unwrap_or(0);
    let d3d11 = srmi.join("d3d11.dll");
    unsafe {
        let lib = LoadLibraryW(wide(loader).as_ptr());
        if lib.is_null() {
            say("ERR loader 0");
            return 2;
        }
        let sym = |n: &[u8]| GetProcAddress(lib, n.as_ptr());
        let (Some(h), Some(w), Some(u)) = (sym(b"HookLibrary\0"), sym(b"WaitForInjection\0"), sym(b"UnhookLibrary\0")) else {
            say("ERR loader 1");
            return 2;
        };
        let hook_fn: HookFn = std::mem::transmute(h);
        let wait_fn: WaitFn = std::mem::transmute(w);
        let unhook_fn: UnhookFn = std::mem::transmute(u);
        let (mut hook, mut mutex): (*mut c_void, *mut c_void) = (std::ptr::null_mut(), std::ptr::null_mut());
        let dll = wide(&d3d11.to_string_lossy());
        let code = hook_fn(dll.as_ptr(), &mut hook, &mut mutex);
        if code != 0 {
            say(&format!("ERR hook {code}"));
            return 2;
        }
        say("HOOKED");
        let tgt = wide(target);
        let parent = if ppid != 0 { OpenProcess(SYNCHRONIZE, 0, ppid) } else { std::ptr::null_mut() };
        let mut injected = false;
        for _ in 0..secs.max(1) {
            if wait_fn(dll.as_ptr(), tgt.as_ptr(), 1) == 0 {
                injected = true;
                break;
            }
            if !parent.is_null() && WaitForSingleObject(parent, 0) != WAIT_TIMEOUT {
                break; // the launcher is gone: take the hook off
            }
        }
        let un = unhook_fn(&mut hook, &mut mutex);
        say(if injected { "INJECTED" } else { "TIMEOUT" });
        say(&format!("UNHOOKED {un}"));
        if injected { 0 } else { 3 }
    }
}

#[cfg(not(windows))]
pub fn hook_main(_args: &[String]) -> i32 {
    2
}

pub struct Hook {
    child: std::process::Child,
    rx: std::sync::mpsc::Receiver<String>,
}

fn hook_error(line: &str) -> String {
    let code = line.rsplit(' ').next().unwrap_or("");
    match code {
        "100" => "another 3DMigoto loader is running (close XXMI Launcher or any other mod loader first)".into(),
        "200" => "Windows could not load SRMI\\d3d11.dll (antivirus may have blocked it)".into(),
        "300" | "400" => format!("the hook could not be installed (code {code})"),
        _ => line.to_string(),
    }
}

/// Starts the hook helper and waits until the hook is in place (call this BEFORE starting the game).
pub fn start_hook(lay: &Layout, target_exe: &str, secs: u32) -> Result<Hook, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut c = std::process::Command::new(exe);
    c.arg("--mod-hook").arg(lay.srmi()).arg(lay.loader_dll()).arg(target_exe).arg(secs.to_string()).arg(std::process::id().to_string());
    c.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).stdin(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    let mut child = c.spawn().map_err(|e| format!("could not start the mod hook: {e}"))?;
    let out = child.stdout.take().ok_or("no output from the mod hook")?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        use std::io::BufRead;
        for l in std::io::BufReader::new(out).lines().map_while(Result::ok) {
            if tx.send(l).is_err() {
                break;
            }
        }
    });
    match rx.recv_timeout(Duration::from_secs(20)) {
        Ok(l) if l == "HOOKED" => Ok(Hook { child, rx }),
        Ok(l) => {
            let _ = child.wait();
            Err(hook_error(&l))
        }
        Err(_) => {
            let _ = child.kill();
            let _ = child.wait();
            Err("the mod hook did not start in time".into())
        }
    }
}

impl Hook {
    /// Blocks until the helper has finished; calls `say` for each status line. Returns true when
    /// 3DMigoto was seen inside the game.
    pub fn finish(mut self, say: impl Fn(&str)) -> bool {
        let mut ok = false;
        while let Ok(l) = self.rx.recv() {
            if l == "INJECTED" {
                ok = true;
            }
            say(&l);
        }
        let _ = self.child.wait();
        ok
    }
    /// The game did not start: take the hook off now.
    pub fn cancel(mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

// ---------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// A temp folder that is removed again when the test ends.
    struct Tmp(PathBuf);
    impl std::ops::Deref for Tmp {
        type Target = PathBuf;
        fn deref(&self) -> &PathBuf {
            &self.0
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn tmp(tag: &str) -> Tmp {
        let p = std::env::temp_dir().join(format!("denia_mods_{tag}_{}_{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir_all(&p).unwrap();
        Tmp(p)
    }
    fn touch(p: &Path, s: &str) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, s).unwrap();
    }
    fn gb_mod(dir: &Path) {
        touch(&dir.join("mod.ini"), "[TextureOverrideBody]\nhash = 12345678\n");
        for f in ["BodyDraw.ib", "BodyPosition.buf", "BodyTexcoord.buf", "BodyBlend.buf", "BodyDiffuse.dds", "HeadDiffuse.dds", "BodyLightMap.dds"] {
            touch(&dir.join(f), "x");
        }
    }
    fn zip_of(path: &Path, files: &[(&str, &str)]) {
        let mut z = zip::ZipWriter::new(fs::File::create(path).unwrap());
        for (n, c) in files {
            z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(c.as_bytes()).unwrap();
        }
        z.finish().unwrap();
    }
    struct TL(Layout, #[allow(dead_code)] Tmp);
    impl std::ops::Deref for TL {
        type Target = Layout;
        fn deref(&self) -> &Layout {
            &self.0
        }
    }
    fn lay() -> TL {
        let t = tmp("lay");
        TL(Layout { root: t.0.clone() }, t)
    }
    fn done(o: Outcome) -> Report {
        match o {
            Outcome::Done(r) => r,
            o => panic!("expected Done, got {o:?}"),
        }
    }

    #[test]
    fn ini_edit_keeps_style() {
        let t = "; c\r\n[Loader]\r\n;target = x\r\ntarget = A.exe\r\nloader = L.exe\r\n[Rendering]\r\ntexture_hash = 1\r\n";
        let r = ini_set(t, "Loader", "target", "StarRail.exe");
        assert!(r.contains("\r\ntarget = StarRail.exe\r\n") && r.contains(";target = x"));
        let r = ini_set(&r, "Rendering", "allow_buffer_resize", "1");
        assert!(r.contains("[Rendering]\r\nallow_buffer_resize = 1\r\ntexture_hash = 1"), "{r}");
        let r = ini_set(&r, "Hunting", "hunting", "0");
        assert!(r.ends_with("[Hunting]\r\nhunting = 0\r\n"), "{r:?}");
        assert_eq!(ini_set(&r, "Loader", "target", "StarRail.exe"), r);
    }

    #[test]
    fn dump_frame_marker_turns_hunting_on_for_one_launch() {
        let l = lay();
        let ini = l.srmi().join("d3dx.ini");
        touch(&ini, "[Hunting]\r\nhunting = 0\r\nanalyse_options = dump_rt dump_tex dump_cb dump_vb dump_ib buf txt\r\n");
        assert!(configure_ini(&l, "StarRail.exe", "DeniaLauncher.exe", (0, 0)).unwrap());
        let off = fs::read_to_string(&ini).unwrap();
        assert!(off.contains("hunting = 0"), "{off}");
        touch(&l.srmi().join("dump-frame.txt"), "on");
        assert!(configure_ini(&l, "StarRail.exe", "DeniaLauncher.exe", (0, 0)).unwrap());
        let on = fs::read_to_string(&ini).unwrap();
        assert!(on.contains("hunting = 2"), "{on}");
        assert!(on.contains("analyse_options = dump_vb dump_ib txt"), "{on}");
        assert!(l.srmi().join("dump-frame.txt").is_file());
    }

    #[test]
    fn disabled_names() {
        assert!(is_disabled_name("DISABLED_Foo") && is_disabled_name("disabledFoo") && !is_disabled_name("Foo"));
        assert_eq!(strip_disabled("DISABLED_Foo Bar"), "Foo Bar");
        assert_eq!(strip_disabled("Foo"), "Foo");
    }

    #[test]
    fn list_and_toggle() {
        let l = lay();
        gb_mod(&l.mods().join("Kafka Dress"));
        gb_mod(&l.mods().join("Category").join("Nested Mod"));
        touch(&l.mods().join("Category").join("readme.txt"), "x");
        touch(&l.mods().join("loose.ini"), "[x]\n");
        fs::create_dir_all(l.mods().join("NotAMod")).unwrap();
        let m = list(&l);
        let names: Vec<_> = m.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, vec!["Kafka Dress", "loose", "Nested Mod"], "{m:?}");
        assert!(m.iter().all(|m| m.enabled));
        let k = m.iter().find(|m| m.name == "Kafka Dress").unwrap();
        let new = set_enabled(&l, &k.rel, false).unwrap();
        assert_eq!(new, PathBuf::from("DISABLED_Kafka Dress"));
        assert!(l.mods().join("DISABLED_Kafka Dress").is_dir() && !l.mods().join("Kafka Dress").exists());
        let m = list(&l);
        assert!(!m.iter().find(|m| m.name == "Kafka Dress").unwrap().enabled);
        // a disabled category locks what is inside it
        fs::rename(l.mods().join("Category"), l.mods().join("DISABLED_Category")).unwrap();
        let m = list(&l);
        let n = m.iter().find(|m| m.name == "Nested Mod").unwrap();
        assert!(!n.enabled && n.locked, "{n:?}");
        fs::rename(l.mods().join("DISABLED_Category"), l.mods().join("Category")).unwrap();
        set_enabled(&l, &new, true).unwrap();
        assert!(l.mods().join("Kafka Dress").is_dir());
        // loose ini
        let p = set_enabled(&l, Path::new("loose.ini"), false).unwrap();
        assert_eq!(p, PathBuf::from("DISABLED_loose.ini"));
        set_enabled(&l, &p, true).unwrap();
        assert!(l.mods().join("loose.ini").is_file());
        // name clash is refused
        gb_mod(&l.mods().join("DISABLED_Kafka Dress"));
        assert!(set_enabled(&l, Path::new("Kafka Dress"), false).is_err());
        assert!(set_enabled(&l, Path::new("../x"), false).is_err());
    }

    #[test]
    fn remove_only_inside_mods() {
        let l = lay();
        gb_mod(&l.mods().join("Dummy Mod"));
        gb_mod(&l.mods().join("Category").join("Nested Dummy"));
        touch(&l.mods().join("loose.ini"), "[x]\n");
        touch(&l.root.join("keep.txt"), "x");
        remove(&l, Path::new("Dummy Mod")).unwrap();
        remove(&l, Path::new("Category").join("Nested Dummy").as_path()).unwrap();
        remove(&l, Path::new("loose.ini")).unwrap();
        assert!(list(&l).is_empty());
        assert!(l.mods().join("Category").is_dir());
        assert!(remove(&l, Path::new("../keep.txt")).is_err());
        assert!(remove(&l, Path::new("")).is_err());
        assert!(remove(&l, Path::new("Dummy Mod")).is_err());
        assert!(l.root.join("keep.txt").is_file() && l.mods().is_dir());
    }

    #[test]
    fn import_gamebanana_zip_wrapper() {
        let l = lay();
        let t = tmp("zip");
        let z = t.join("Kafka Casual Outfit.zip");
        zip_of(&z, &[("Kafka Casual Outfit/mod.ini", "[a]"), ("Kafka Casual Outfit/BodyPosition.buf", "1"), ("Kafka Casual Outfit/BodyTexcoord.buf", "1"), ("Kafka Casual Outfit/BodyDraw.ib", "1"), ("Kafka Casual Outfit/Textures/BodyDiffuse.dds", "1"), ("Kafka Casual Outfit/Textures/HeadDiffuse.dds", "1"), ("Kafka Casual Outfit/installer.exe", "MZ")]);
        let r = done(import(&l, &[z], &Answers::new()));
        assert_eq!(r.mods, vec!["Kafka Casual Outfit"]);
        assert!(l.mods().join("Kafka Casual Outfit").join("Textures").join("BodyDiffuse.dds").is_file());
        assert!(l.mods().join("Kafka Casual Outfit").join("BodyPosition.buf").is_file());
        assert!(!l.mods().join("Kafka Casual Outfit").join("installer.exe").exists());
        assert!(r.notes.iter().any(|n| n.contains("installer.exe")), "{:?}", r.notes);
        assert!(!l.staging().exists() || sorted_children(&l.staging()).is_empty());
    }

    #[test]
    fn import_zip_without_wrapper_uses_zip_name() {
        let l = lay();
        let t = tmp("zip2");
        let z = t.join("Seele.zip");
        zip_of(&z, &[("a.ini", "[a]"), ("Body.buf", "1"), ("Sub/x.dds", "1")]);
        let r = done(import(&l, &[z], &Answers::new()));
        assert_eq!(r.mods, vec!["Seele"]);
        assert!(l.mods().join("Seele").join("Sub").join("x.dds").is_file());
    }

    #[test]
    fn import_folder_and_loose_files() {
        let l = lay();
        let t = tmp("dir");
        gb_mod(&t.join("FolderMod"));
        let r = done(import(&l, &[t.join("FolderMod")], &Answers::new()));
        assert_eq!(r.mods, vec!["FolderMod"]);
        let loose = t.join("loose");
        gb_mod(&loose);
        let files: Vec<PathBuf> = sorted_children(&loose);
        let r = done(import(&l, &files, &Answers::new()));
        assert_eq!(r.mods, vec!["mod"]);
        assert!(l.mods().join("mod").join("BodyDiffuse.dds").is_file());
        // no ini
        let only = t.join("only.dds");
        touch(&only, "x");
        assert!(matches!(import(&l, &[only], &Answers::new()), Outcome::Rejected(_)));
    }

    #[test]
    fn import_collection_splits_and_rejects_non_mods() {
        let l = lay();
        let t = tmp("coll");
        gb_mod(&t.join("pack").join("Mod A"));
        gb_mod(&t.join("pack").join("Mod B"));
        touch(&t.join("pack").join("readme.txt"), "x");
        let r = done(import(&l, &[t.join("pack")], &Answers::new()));
        assert_eq!(r.mods, vec!["Mod A", "Mod B"]);
        touch(&t.join("nomod").join("Body.buf"), "x");
        touch(&t.join("nomod").join("Body.dds"), "x");
        match import(&l, &[t.join("nomod")], &Answers::new()) {
            Outcome::Rejected(w) => assert!(w.contains("no .ini"), "{w}"),
            o => panic!("{o:?}"),
        }
    }

    #[test]
    fn import_asks_instead_of_guessing() {
        let l = lay();
        let t = tmp("ask");
        // already installed -> ask
        gb_mod(&l.mods().join("Dup"));
        gb_mod(&t.join("Dup"));
        let items = vec![t.join("Dup")];
        let q = match import(&l, &items, &Answers::new()) {
            Outcome::Ask(q) => q,
            o => panic!("{o:?}"),
        };
        assert_eq!(q.key, "dup:Dup");
        assert_eq!(list(&l).len(), 1, "nothing written before the answer");
        let mut a = Answers::new();
        a.insert(q.key.clone(), true);
        let r = done(import(&l, &items, &a));
        assert_eq!(r.mods, vec!["Dup_2"]);
        a.insert("dup:Dup".into(), false);
        let r = done(import(&l, &items, &a));
        assert!(r.mods.is_empty());
        // a disabled copy counts as installed
        fs::rename(l.mods().join("Dup"), l.mods().join("DISABLED_Dup")).unwrap();
        assert!(matches!(import(&l, &items, &Answers::new()), Outcome::Ask(_)));

        // ShaderFixes
        gb_mod(&t.join("WithShader"));
        touch(&t.join("WithShader").join("ShaderFixes").join("abc-ps_replace.txt"), "x");
        let items = vec![t.join("WithShader")];
        let q = match import(&l, &items, &Answers::new()) {
            Outcome::Ask(q) => q,
            o => panic!("{o:?}"),
        };
        assert!(q.key.starts_with("shader:"));
        let mut a = Answers::new();
        a.insert(q.key, true);
        let r = done(import(&l, &items, &a));
        assert_eq!(r.mods, vec!["WithShader"]);
        assert!(l.shader_fixes().join("abc-ps_replace.txt").is_file());

        // full 3DMigoto package
        let full = t.join("full");
        touch(&full.join("d3dx.ini"), "[x]");
        touch(&full.join("d3d11.dll"), "MZ");
        touch(&full.join("3DMigoto Loader.exe"), "MZ");
        gb_mod(&full.join("Mods").join("InnerMod"));
        let items = vec![full.clone()];
        let q = match import(&l, &items, &Answers::new()) {
            Outcome::Ask(q) => q,
            o => panic!("{o:?}"),
        };
        assert!(q.key.starts_with("full:"));
        let mut a = Answers::new();
        a.insert(q.key, true);
        let r = done(import(&l, &items, &a));
        assert_eq!(r.mods, vec!["InnerMod"]);
        assert!(!l.mods().join("InnerMod").join("d3d11.dll").exists() && !l.srmi().join("d3dx.ini").exists());
    }

    #[test]
    fn zip_slip_is_ignored() {
        let l = lay();
        let t = tmp("slip");
        let z = t.join("Evil.zip");
        zip_of(&z, &[("../../evil.ini", "x"), ("Evil/mod.ini", "[a]"), ("C:\\evil2.ini", "x")]);
        let r = done(import(&l, &[z], &Answers::new()));
        assert_eq!(r.mods, vec!["Evil"]);
        assert!(!l.root.parent().unwrap().join("evil.ini").exists());
    }

    #[test]
    fn rar_without_tar_support_is_rejected_cleanly() {
        let l = lay();
        let t = tmp("rar");
        let f = t.join("Broken.rar");
        touch(&f, "not really a rar");
        assert!(matches!(import(&l, &[f], &Answers::new()), Outcome::Rejected(_)));
    }

    #[test]
    fn marker_controls_installed() {
        let l = lay();
        assert!(!l.installed());
    }

    #[test]
    #[ignore]
    fn real_download_and_deploy() {
        let l = lay();
        install(&l, &|_, _| {}).unwrap();
        assert!(l.installed());
        assert!(l.mods().is_dir());
        let ini = fs::read_to_string(l.srmi().join("d3dx.ini")).unwrap();
        assert!(ini.contains("include_recursive = Mods"));
        assert!(configure_ini(&l, "StarRail.exe", "DeniaLauncher.exe", (1920, 1080)).unwrap());
        let ini = fs::read_to_string(l.srmi().join("d3dx.ini")).unwrap();
        assert!(ini.contains("loader = DeniaLauncher.exe") && ini.contains("allow_buffer_resize = 1") && ini.contains("screen_width = 1920"));
        assert!(!configure_ini(&l, "StarRail.exe", "DeniaLauncher.exe", (1920, 1080)).unwrap());
        eprintln!("{}", l.root.display());
    }
}
