//! Embeds the Denia launcher icon into DeniaLauncher.exe so Explorer and the taskbar show it.

fn main() {
    #[cfg(target_os = "windows")]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/denia-launcher.ico");
        res.set("FileDescription", "Denia Launcher");
        res.set("ProductName", "Denia Launcher");
        res.set("OriginalFilename", "DeniaLauncher.exe");
        let ver = std::env::var("CARGO_PKG_VERSION").expect("CARGO_PKG_VERSION");
        res.set("ProductVersion", &ver);
        res.set("FileVersion", &ver);
        println!("cargo:rerun-if-changed=assets/denia-launcher.ico");
        res.compile().expect("embedding the Windows exe icon");
    }
}
