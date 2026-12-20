//! Embeds the Denia launcher icon into DeniaLauncherSetup.exe and pre-converts the 64x64 and
//! 128x128 frames of that .ico into raw RGBA in OUT_DIR, so setup never decodes the large
//! 1138x1138 PNG at startup but still shows the Denia icon on the taskbar and in the window.

use std::path::{Path, PathBuf};

/// Decodes one 32-bit BMP (DIB) frame of an .ico into top-down RGBA.
fn dib_frame_rgba(d: &[u8], size: usize) -> Vec<u8> {
    let hdr = u32::from_le_bytes(d[0..4].try_into().unwrap()) as usize;
    let bpp = u16::from_le_bytes(d[14..16].try_into().unwrap());
    assert!(hdr == 40 && bpp == 32, "expected a 32-bit BMP icon frame");
    let px = &d[hdr..hdr + size * size * 4];
    let mut out = Vec::with_capacity(px.len());
    for y in (0..size).rev() {
        for p in px[y * size * 4..(y + 1) * size * 4].chunks(4) {
            out.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
        }
    }
    out
}

fn write_ico_frame(ico: &[u8], size: usize, out: &Path) {
    let n = u16::from_le_bytes(ico[4..6].try_into().unwrap()) as usize;
    for i in 0..n {
        let e = &ico[6 + 16 * i..6 + 16 * i + 16];
        let w = if e[0] == 0 { 256 } else { e[0] as usize };
        if w == size {
            let len = u32::from_le_bytes(e[8..12].try_into().unwrap()) as usize;
            let off = u32::from_le_bytes(e[12..16].try_into().unwrap()) as usize;
            std::fs::write(out, dib_frame_rgba(&ico[off..off + len], size)).expect("writing icon rgba");
            return;
        }
    }
    panic!("no {size}x{size} frame in {}", out.display());
}

fn main() {
    let ico = Path::new(env!("CARGO_MANIFEST_DIR")).join("../launcher/assets/denia-launcher.ico");
    println!("cargo:rerun-if-changed={}", ico.display());
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let bytes = std::fs::read(&ico).expect("reading denia-launcher.ico");
    write_ico_frame(&bytes, 64, &out_dir.join("window_icon_64.rgba"));
    write_ico_frame(&bytes, 128, &out_dir.join("badge_128.rgba"));
    #[cfg(target_os = "windows")]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon(ico.to_str().expect("icon path"));
        res.set("FileDescription", "Denia Launcher Setup");
        res.set("ProductName", "Denia Launcher Setup");
        res.set("OriginalFilename", "DeniaLauncherSetup.exe");
        let ver = std::env::var("CARGO_PKG_VERSION").expect("CARGO_PKG_VERSION");
        res.set("ProductVersion", &ver);
        res.set("FileVersion", &ver);
        // Ask for administrator rights on launch, like Denia Launcher / HoYoPlay Setup (UAC prompt before the window opens).
        // Linked only into the exe (rustc-link-arg-bins), so the unit-test binary still runs without elevation.
        let manifest = out_dir.join("setup.manifest");
        std::fs::write(&manifest, r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="requireAdministrator" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
</assembly>
"#).expect("writing setup manifest");
        let rc = out_dir.join("setup_manifest.rc");
        std::fs::write(&rc, format!("1 24 \"{}\"\n", manifest.display().to_string().replace('\\', "\\\\"))).expect("writing manifest rc");
        let res_out = out_dir.join("setup_manifest.res");
        let rc_exe = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin\10.0.26100.0\x64\rc.exe");
        let status = std::process::Command::new(rc_exe).arg("/nologo").arg("/fo").arg(&res_out).arg(&rc).status().expect("running rc.exe");
        assert!(status.success(), "rc.exe failed on setup manifest");
        println!("cargo:rustc-link-arg-bin=DeniaLauncherSetup={}", res_out.display());
        res.compile().expect("embedding the Windows exe icon");
    }
}
