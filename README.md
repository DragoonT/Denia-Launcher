# Denia Launcher

## About Denia Launcher

Denia Launcher is a desktop game launcher written in Rust (egui). It is inspired by the idea of HoYoPlay, but it is not a full recreation of HoYoPlay: it keeps the familiar launcher look and adds custom features made by DragoonT.

This repository is the open-source **template** of Denia Launcher. It contains the launcher window (`DeniaLauncher.exe`) and the Setup / Uninstall program (`DeniaLauncherSetup.exe`).

> **Note about releases vs this template**
>
> The prebuilt release (`DeniaLauncherSetup.exe`) includes more features than the open-source template in this repository. To test or build the template itself, follow the instructions in this README.

## Preview

Main window, with the animated background:

https://github.com/user-attachments/assets/0c33a32b-35df-46a8-8f95-4edd8f218c8c

Settings window:

![Denia Launcher settings](docs/preview-settings.png)

## Requirements

- Windows 10 or Windows 11 (64-bit)
- [Rust](https://rustup.rs/) toolchain (`rustup`, which installs `cargo` and `rustc`), MSVC target
- Microsoft C++ Build Tools (Visual Studio Build Tools with the "Desktop development with C++" workload), needed by Rust on Windows
- Git, to clone this repository

Clone the repository and open it:

```
git clone https://github.com/DragoonT/Denia-Launcher.git
cd Denia-Launcher
```

## How to run

Run the launcher template directly:

```
cargo run --bin DeniaLauncher
```

Run the Setup template directly:

```
cargo run --bin DeniaLauncherSetup
```

## How to build

### Normal portable exe

```
cargo build --release --bin DeniaLauncher
```

The portable launcher is written to `target\release\DeniaLauncher.exe`. It can be started from any folder.

### Setup / Uninstall installer exe

```
cargo build --release --bin DeniaLauncherSetup
```

The installer is written to `target\release\DeniaLauncherSetup.exe`.

How Setup installs:

1. Put `DeniaLauncher.exe` (built above) in the same folder as `DeniaLauncherSetup.exe`. This template installs that local file and does not download the launcher.
2. Run `DeniaLauncherSetup.exe` and choose the install folder. The default is `C:\Program Files\Denia Launcher`.
3. Setup copies `DeniaLauncher.exe` into the install folder, copies itself there as `uninstall.exe`, creates the desktop and Start menu shortcuts, and adds Denia Launcher to Windows Apps & Features.
4. Running `uninstall.exe` (or uninstalling from Apps & Features) opens the same window as Setup and removes the installed launcher.

To build both at once:

```
cargo build --release
```

## License

Copyright (c) 2026 DragoonT. Denia Launcher is free for personal, non-commercial use and learning only. Selling, reselling, commercial distribution, paywalling, scamming, phishing, or impersonating DragoonT, Denia Launcher, or any game publisher is strictly not allowed. See [LICENSE](LICENSE) for the full terms.
