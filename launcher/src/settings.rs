//! Persistent launcher settings, kept in the user's app-data folder like the original
//! (electron-store "settings").

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// One slot in the main-view background list (HoYoPlay-style).
/// `media` is a GIF (or a video path); `image` is a still, used on its own or as the
/// paused fallback when a GIF is also set.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct BackgroundItem {
    #[serde(default)]
    pub media: String,
    #[serde(default)]
    pub image: String,
}

/// A Background pick in Settings: a built-in key or "file" with the user's file. Nothing changes
/// on the main view until Save applies it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BgPick {
    pub choice: String,
    pub file: String,
}

/// The background a choice stands for (also used for the Settings preview before Save).
pub fn background_item(choice: &str, file: &str) -> Option<BackgroundItem> {
    match choice {
        "none" => None,
        "file" if file.is_empty() => None,
        "file" if crate::bgmedia::is_media_path(file) => Some(BackgroundItem { media: file.into(), image: String::new() }),
        "file" => Some(BackgroundItem { media: String::new(), image: file.into() }),
        k => Some(BackgroundItem { media: crate::theme::builtin::video_key(k).unwrap_or_default(), image: k.into() }),
    }
}

impl BackgroundItem {
    pub fn has_media(&self) -> bool {
        !self.media.trim().is_empty()
    }
    pub fn has_image(&self) -> bool {
        let i = self.image.trim();
        !i.is_empty() && i != "none"
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub game_path: String,
    pub run_game_as_admin: bool,
    /// Ask for administrator rights when the launcher opens (like HoYoPlay), so the game,
    /// which needs them, starts from it without a second prompt. If the user clicks No or
    /// Cancel on the UAC prompt, the launcher exits and does not open a non-elevated window.
    pub run_launcher_as_admin: bool,
    pub window: [f32; 2],
    pub background_image: String,
    /// The Background dropdown: a built-in key ("builtin:denia-banner", ...) or "file".
    /// Empty means older settings: background_image decides, else Denia Banner.
    #[serde(default)]
    pub background: String,
    /// The user's own image, GIF or MP4 for the "file" choice.
    #[serde(default)]
    pub background_file: String,
    /// Stop was pressed on the main view: the still image of the background shows, also after a restart.
    #[serde(default)]
    pub background_paused: bool,
    pub overlay_text: String,

    #[serde(default = "default_true")]
    /// Windows toasts (game started/closed).
    pub notifications: bool,
    /// The X button: "close" quits, "tray" hides to the system tray.
    pub close_action: String,
    /// Settings > Mods: load 3DMigoto/SRMI mods into the game the way XXMI Launcher does.
    /// Off by default; off = no loader, nothing placed or changed in the game folder.
    #[serde(default)]
    pub use_mods: bool,
    /// Settings > General > Language: a code from i18n::LANGS ("en", "th", "zh", "zh-tw", "ja", "ko", "de", ...). Missing: English.
    #[serde(default = "default_language")]
    pub language: String,
}

fn default_language() -> String {
    "en".into()
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            game_path: String::new(),
            run_game_as_admin: false,
            run_launcher_as_admin: true,
            window: [1260.0, 720.0],
            background_image: String::new(),
            background: String::new(),
            background_file: String::new(),
            background_paused: false,
            overlay_text: String::new(),
            notifications: true,
            close_action: "close".into(),
            use_mods: false,
            language: default_language(),
        }
    }
}

/// Where the launcher keeps everything the user owns (settings.json, data/, config/, logs/,
/// backups/): the folder the exe is in. Only when that folder
/// cannot be written (for example under Program Files) does it fall back to
/// `%APPDATA%\DeniaLauncher`, with a warning. Nothing is kept in %TEMP%.
pub struct Home {
    pub dir: PathBuf,
    /// `<repo>` when running from `<repo>\target\...` (dev builds:
    /// launcher state goes to `target\launcher-state`).
    pub dev_repo: Option<PathBuf>,
    /// Set when the exe's folder was not writable.
    pub warning: Option<String>,
    /// Set when an older build's files were copied from app data on the first start here.
    pub migrated: Option<String>,
}

fn is_repo(d: &Path) -> bool {
    d.join("Cargo.toml").is_file() && d.join("resources").is_dir()
}

fn writable(dir: &Path) -> bool {
    let probe = dir.join(".denia-write-test");
    let ok = std::fs::create_dir_all(dir).is_ok() && std::fs::write(&probe, b"ok").is_ok();
    let _ = std::fs::remove_file(&probe);
    ok
}

pub fn home() -> &'static Home {
    static H: std::sync::OnceLock<Home> = std::sync::OnceLock::new();
    H.get_or_init(|| {
        migrate_legacy_appdata();
        let exe = std::env::current_exe().ok();
        let exe_dir = exe.as_ref().and_then(|e| e.parent().map(Path::to_path_buf)).unwrap_or_else(|| PathBuf::from("."));
        let dev_repo = exe
            .as_ref()
            .and_then(|e| e.ancestors().find(|d| d.file_name().is_some_and(|n| n.eq_ignore_ascii_case("target"))).and_then(|t| t.parent()).filter(|r| is_repo(r)).map(Path::to_path_buf));
        let want = match &dev_repo {
            Some(r) => r.join("target").join("launcher-state"),
            None => exe_dir,
        };
        let (dir, warning) = if writable(&want) {
            (want, None)
        } else {
            let fb = appdata_dir();
            let w = format!("The launcher's folder {} cannot be written, so your data, settings and logs are kept in {} instead. Move DeniaLauncher.exe to a folder you can write to (not Program Files) to keep everything beside it.", want.display(), fb.display());
            (fb, Some(w))
        };
        let migrated = if dev_repo.is_none() && warning.is_none() { migrate_from_appdata(&dir) } else { None };
        Home { dir, dev_repo, warning, migrated }
    })
}

/// First start in a folder: copy the settings an older build kept in `%APPDATA%\DeniaLauncher`.
/// The old folder is left as it was.
fn migrate_from_appdata(dir: &Path) -> Option<String> {
    let old = appdata_dir();
    if dir.join("settings.json").exists() || !old.join("settings.json").is_file() || old == dir {
        return None;
    }
    let mut n = 0;
    if let Ok(s) = std::fs::read_to_string(old.join("settings.json")).map_err(|_| ()).and_then(|t| serde_json::from_str::<serde_json::Value>(&t).map_err(|_| ())) {
        if serde_json::to_string_pretty(&s).ok().is_some_and(|t| std::fs::write(dir.join("settings.json"), t).is_ok()) {
            n += 1;
        }
    }
    Some(format!("Copied {n} files from the previous location {} (left in place; delete it when you no longer need it)", old.display()))
}


pub fn app_dir() -> PathBuf {
    home().dir.clone()
}


fn default_true() -> bool {
    true
}

fn appdata_base() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."))
}

fn appdata_dir() -> PathBuf {
    appdata_base().join("DeniaLauncher")
}

fn legacy_appdata_dir() -> PathBuf {
    appdata_base().join("SparkleLauncher")
}

/// Copy an older app-data folder into `%APPDATA%\DeniaLauncher` when the new folder has no
/// settings yet, so a rename of the launcher does not drop the user's files. The old folder
/// is left in place.
fn migrate_legacy_appdata() {
    let new = appdata_dir();
    if new.join("settings.json").is_file() {
        return;
    }
    let old = [legacy_appdata_dir()]
        .into_iter()
        .find(|d| d != &new && d.join("settings.json").is_file());
    let Some(old) = old else {
        return;
    };
    let _ = std::fs::create_dir_all(&new);
    let _ = std::fs::copy(old.join("settings.json"), new.join("settings.json"));
}

fn file() -> PathBuf {
    app_dir().join("settings.json")
}

impl Settings {
    pub fn load() -> Settings {
        std::fs::read_to_string(file())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }
    /// The dropdown's current value: a built-in key or "file" ("none" when older settings removed it).
    pub fn background_choice(&self) -> String {
        let c = self.background.trim();
        if !c.is_empty() {
            return c.to_string();
        }
        match self.background_image.trim() {
            "" => crate::theme::builtin::BG_DEFAULT.to_string(),
            "none" => "none".into(),
            k if k.starts_with("builtin:") => k.to_string(),
            _ => "file".into(),
        }
    }

    /// The user's own file for the "file" choice (older settings kept it in background_image).
    fn background_file_path(&self) -> &str {
        match self.background_file.trim() {
            "" if self.background_choice() == "file" => self.background_image.trim(),
            f => f,
        }
    }

    /// What the main view shows: a still, a video/GIF, or a built-in video with its still for Stop.
    pub fn current_background(&self) -> Option<BackgroundItem> {
        background_item(&self.background_choice(), self.background_file_path())
    }

    /// The saved Background choice, as Settings > Background starts editing it.
    pub fn bg_pick(&self) -> BgPick {
        BgPick { choice: self.background_choice(), file: self.background_file_path().to_string() }
    }

    /// Save in Settings > Background: the pick becomes the main view's background.
    pub fn apply_bg_pick(&mut self, p: &BgPick) {
        self.background = p.choice.clone();
        self.background_file = p.file.clone();
    }

    pub fn save(&self) {
        let _ = std::fs::create_dir_all(app_dir());
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let tmp = file().with_extension("json.tmp");
            if std::fs::write(&tmp, s).is_ok() {
                let _ = std::fs::rename(&tmp, file());
            }
        }
    }
}

#[cfg(test)]
mod bg_tests {
    use super::*;

    #[test]
    fn fresh_settings_default_to_the_denia_banner_video_with_its_still() {
        let s = Settings::default();
        let it = s.current_background().unwrap();
        assert_eq!((it.media.as_str(), it.image.as_str()), ("builtin:denia-banner.mp4", "builtin:denia-banner"));
        assert!(!s.background_paused);
    }

    #[test]
    fn language_defaults_to_english_and_round_trips() {
        assert_eq!(Settings::default().language, "en");
        let old: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(old.language, "en", "settings.json without language");
        let mut s = Settings::default();
        s.language = "th".into();
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back.language, "th");
    }

    #[test]
    fn choice_and_stop_survive_a_save_round_trip_and_old_settings_still_load() {
        let mut s = Settings::default();
        s.background = "builtin:denia-convene".into();
        s.background_paused = true;
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert!(back.background_paused);
        assert_eq!(back.current_background().unwrap().media, "builtin:denia-convene.mp4");
        let old: Settings = serde_json::from_str(r#"{"background_image":"builtin:cyrene","backgrounds":[],"background_index":2}"#).unwrap();
        assert_eq!(old.current_background().unwrap(), BackgroundItem { media: String::new(), image: "builtin:cyrene".into() });
        let file: Settings = serde_json::from_str(r#"{"background_image":"C:/x/clip.mp4"}"#).unwrap();
        assert_eq!(file.current_background().unwrap().media, "C:/x/clip.mp4");
    }

    #[test]
    fn a_background_pick_changes_nothing_until_save() {
        let mut s = Settings::default();
        let mut pick = s.bg_pick();
        assert_eq!(pick, BgPick { choice: "builtin:denia-banner".into(), file: String::new() });
        pick.choice = "builtin:cyrene".into();
        assert_eq!(s.current_background().unwrap().image, "builtin:denia-banner", "picking alone must not switch");
        assert_eq!(background_item(&pick.choice, &pick.file).unwrap().image, "builtin:cyrene", "the preview shows the pick");
        s.apply_bg_pick(&pick);
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back.current_background().unwrap(), BackgroundItem { media: String::new(), image: "builtin:cyrene".into() });
        assert_eq!(back.bg_pick(), pick);
    }
}
