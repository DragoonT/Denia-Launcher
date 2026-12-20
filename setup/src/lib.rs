use std::path::PathBuf;

pub mod install;
pub mod ui;

pub struct Args {
    pub uninstall: bool,
    pub dir: Option<PathBuf>,
    /// Set on the elevated copy that continues an install/uninstall started without admin rights.
    pub install: bool,
    pub desktop: bool,
    pub start_menu: bool,
    /// Start the install/uninstall right away (the elevated copy continues what the user clicked).
    pub go: bool,
    /// --clear 1: the elevated copy keeps the Also Clear User Data choice.
    pub clear_user_data: bool,
    /// Running as the %TEMP% copy started by uninstall.exe from inside the install folder.
    pub temp_uninstall: bool,
}

