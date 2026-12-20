//! Thin wrappers over the Windows calls the launcher needs. Every function has a portable
//! fallback so the crate still builds (and can render screenshots) on Linux.

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, HWND};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::UI::Shell::{ShellExecuteExW, SHELLEXECUTEINFOW};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SetForegroundWindow, ShowWindow, SW_HIDE, SW_SHOW, SW_SHOWNORMAL,
    };

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }


    /// ShellExecute so an exe that asks for admin rights (StarRail.exe does) gets its UAC
    /// prompt instead of failing with "elevation required".
    pub fn shell_execute(file: &str, dir: Option<&str>, admin: bool) -> Result<(), String> {
        let verb = wide(if admin { "runas" } else { "open" });
        let file_w = wide(file);
        let dir_w = dir.map(wide);
        unsafe {
            let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
            info.lpVerb = verb.as_ptr();
            info.lpFile = file_w.as_ptr();
            info.lpDirectory = dir_w.as_ref().map(|d| d.as_ptr()).unwrap_or(std::ptr::null());
            info.nShow = SW_SHOWNORMAL;
            if ShellExecuteExW(&mut info) == 0 {
                return Err(std::io::Error::last_os_error().to_string());
            }
        }
        Ok(())
    }

    /// Opens a link or folder. From an elevated launcher it goes through explorer.exe, which
    /// hands it to the user's normal (not elevated) shell, so the browser never runs as admin.
    pub fn open(target: &str) -> bool {
        if is_elevated() {
            return std::process::Command::new("explorer.exe").arg(target).spawn().is_ok();
        }
        shell_execute(target, None, false).is_ok()
    }

    /// True when this process runs with administrator rights (UAC elevated).
    pub fn is_elevated() -> bool {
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


    /// Starts this exe again through the UAC prompt ("runas") with `params`.
    /// Ok(true) = the elevated copy started; Ok(false) = the prompt was declined.
    pub fn relaunch_elevated(params: &str) -> Result<bool, String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let dir = exe.parent().map(|d| d.to_string_lossy().to_string()).unwrap_or_default();
        let verb = wide("runas");
        let file_w = wide(&exe.to_string_lossy());
        let params_w = wide(params);
        let dir_w = wide(&dir);
        unsafe {
            let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
            info.lpVerb = verb.as_ptr();
            info.lpFile = file_w.as_ptr();
            info.lpParameters = params_w.as_ptr();
            info.lpDirectory = dir_w.as_ptr();
            info.nShow = SW_SHOWNORMAL;
            if ShellExecuteExW(&mut info) == 0 {
                let e = std::io::Error::last_os_error();
                // ERROR_CANCELLED: "No" on the UAC prompt
                return if e.raw_os_error() == Some(1223) { Ok(false) } else { Err(e.to_string()) };
            }
        }
        Ok(true)
    }

    /// True when a process with this exe name (e.g. "StarRail.exe") is running. Read only:
    /// the launcher never kills the game.
    pub fn process_running(exe_name: &str) -> bool {
        let want = exe_name.to_lowercase();
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap.is_null() || snap as isize == -1 {
                return false;
            }
            let mut e: PROCESSENTRY32W = std::mem::zeroed();
            e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
            let mut found = false;
            if Process32FirstW(snap, &mut e) != 0 {
                loop {
                    let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
                    let name = String::from_utf16_lossy(&e.szExeFile[..len]).to_lowercase();
                    if name == want {
                        found = true;
                        break;
                    }
                    if Process32NextW(snap, &mut e) == 0 {
                        break;
                    }
                }
            }
            CloseHandle(snap);
            found
        }
    }

    pub fn show_window(hwnd: isize, show: bool) {
        if hwnd == 0 {
            return;
        }
        unsafe {
            ShowWindow(hwnd as HWND, if show { SW_SHOW } else { SW_HIDE });
            if show {
                SetForegroundWindow(hwnd as HWND);
            }
        }
    }


    /// Shows a window that was hidden (tray) or minimized, and brings it to the front.
    pub fn restore_window(hwnd: isize) {
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_RESTORE;
        if hwnd == 0 {
            return;
        }
        unsafe {
            ShowWindow(hwnd as HWND, SW_RESTORE);
            SetForegroundWindow(hwnd as HWND);
        }
    }

    // ---- one launcher per Windows session ----
    // Only one launcher runs at a time, so a
    // second start only brings the first window to the front and ends.

    /// Held by the one running launcher. Dropping it lets another launcher start.
    pub struct InstanceGuard {
        mutex: HANDLE,
        event: HANDLE,
        stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    }
    unsafe impl Send for InstanceGuard {}
    unsafe impl Sync for InstanceGuard {}

    impl InstanceGuard {
        /// Calls `f` each time another launcher was started and asked this one to show itself.
        pub fn on_show(&self, f: impl Fn() + Send + 'static) {
            use std::sync::atomic::Ordering;
            use windows_sys::Win32::System::Threading::WaitForSingleObject;
            let ev = self.event as isize;
            let stop = self.stop.clone();
            let _ = std::thread::Builder::new().name("denia-instance".into()).spawn(move || {
                while !stop.load(Ordering::SeqCst) {
                    match unsafe { WaitForSingleObject(ev as HANDLE, 500) } {
                        0 => f(),
                        0x102 => {}
                        _ => break,
                    }
                }
            });
        }
    }
    impl Drop for InstanceGuard {
        fn drop(&mut self) {
            self.stop.store(true, std::sync::atomic::Ordering::SeqCst);
            unsafe {
                CloseHandle(self.event);
                CloseHandle(self.mutex);
            }
        }
    }

    fn instance_names() -> (Vec<u16>, Vec<u16>) {
        // `DENIA_INSTANCE_NAME` (checks only) gives a test launcher its own name
        let suffix = std::env::var("DENIA_INSTANCE_NAME").unwrap_or_default();
        (wide(&format!("Local\\DeniaLauncher{suffix}")), wide(&format!("Local\\DeniaLauncherShow{suffix}")))
    }

    fn try_acquire_instance() -> Option<InstanceGuard> {
        use windows_sys::Win32::Foundation::{GetLastError, SetLastError, ERROR_ALREADY_EXISTS};
        use windows_sys::Win32::Security::{InitializeSecurityDescriptor, SetSecurityDescriptorDacl, SECURITY_ATTRIBUTES, SECURITY_DESCRIPTOR};
        use windows_sys::Win32::System::Threading::{CreateEventW, CreateMutexW};
        let (mname, ename) = instance_names();
        unsafe {
            // no DACL: a normal launcher can see the objects of an elevated one (and the reverse)
            let mut sd: SECURITY_DESCRIPTOR = std::mem::zeroed();
            InitializeSecurityDescriptor(&mut sd as *mut _ as *mut _, 1);
            SetSecurityDescriptorDacl(&mut sd as *mut _ as *mut _, 1, std::ptr::null(), 0);
            let sa = SECURITY_ATTRIBUTES { nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: &mut sd as *mut _ as *mut _, bInheritHandle: 0 };
            SetLastError(0);
            let m = CreateMutexW(&sa, 0, mname.as_ptr());
            let err = GetLastError();
            if m.is_null() {
                return None;
            }
            if err == ERROR_ALREADY_EXISTS {
                CloseHandle(m);
                return None;
            }
            let ev = CreateEventW(&sa, 0, 0, ename.as_ptr());
            if ev.is_null() {
                CloseHandle(m);
                return None;
            }
            Some(InstanceGuard { mutex: m, event: ev, stop: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)) })
        }
    }

    /// Becomes the one running launcher. Waits up to `wait_ms` for another one that is just
    /// closing (an elevated restart). None = another launcher is running.
    pub fn acquire_instance(wait_ms: u64) -> Option<InstanceGuard> {
        let t0 = std::time::Instant::now();
        loop {
            if let Some(g) = try_acquire_instance() {
                return Some(g);
            }
            if t0.elapsed().as_millis() as u64 >= wait_ms {
                return None;
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
    }

    /// Asks the running launcher to show its window. False when none answered.
    pub fn ping_instance() -> bool {
        use windows_sys::Win32::System::Threading::{OpenEventW, SetEvent};
        let (_, ename) = instance_names();
        unsafe {
            let ev = OpenEventW(0x0002, 0, ename.as_ptr());
            if ev.is_null() {
                return false;
            }
            let ok = SetEvent(ev) != 0;
            CloseHandle(ev);
            ok
        }
    }

    /// Runs `f` (a call that may make Windows show a dialog of its own, such as the root
    /// certificate "Security Warning") and, while it runs, brings every new dialog box of this
    /// process to the front. Windows opens that warning without an owner, so it otherwise
    /// lands behind the launcher and the user has to find it in the taskbar.
    pub fn raise_dialogs_during<T>(f: impl FnOnce() -> T) -> T {
        raise_dialogs_counted(f).0
    }

    /// `raise_dialogs_during`, also returning how many new dialog boxes it brought forward.
    pub fn raise_dialogs_counted<T>(f: impl FnOnce() -> T) -> (T, usize) {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;
        let before = dialogs();
        let stop = Arc::new(AtomicBool::new(false));
        let watcher = {
            let stop = stop.clone();
            std::thread::spawn(move || {
                let mut raised: Vec<(isize, u32)> = vec![];
                while !stop.load(Ordering::Relaxed) {
                    for h in dialogs() {
                        if before.contains(&h) {
                            continue;
                        }
                        match raised.iter_mut().find(|(r, _)| *r == h) {
                            // a few tries: the first one can come before the box is ready
                            Some((_, n)) if *n < 5 && !is_foreground(h) => {
                                *n += 1;
                                bring_to_front(h);
                            }
                            Some(_) => {}
                            None => {
                                raised.push((h, 1));
                                bring_to_front(h);
                            }
                        }
                    }
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
                raised.len()
            })
        };
        let r = f();
        stop.store(true, Ordering::Relaxed);
        let n = watcher.join().unwrap_or(0);
        (r, n)
    }

    /// Visible top-level dialog boxes (class #32770) of this process.
    pub fn dialogs() -> Vec<isize> {
        use windows_sys::Win32::Foundation::{BOOL, LPARAM};
        use windows_sys::Win32::UI::WindowsAndMessaging::{EnumWindows, GetClassNameW, GetWindowThreadProcessId, IsWindowVisible};
        unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
            let out = &mut *(l as *mut Vec<isize>);
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, &mut pid);
            if pid != std::process::id() || IsWindowVisible(h) == 0 {
                return 1;
            }
            let mut buf = [0u16; 16];
            let n = GetClassNameW(h, buf.as_mut_ptr(), buf.len() as i32);
            if String::from_utf16_lossy(&buf[..n.max(0) as usize]) == "#32770" {
                out.push(h as isize);
            }
            1
        }
        let mut out: Vec<isize> = vec![];
        unsafe { EnumWindows(Some(each), &mut out as *mut Vec<isize> as LPARAM) };
        out
    }

    fn is_foreground(h: isize) -> bool {
        unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow() as isize == h }
    }

    /// Puts `h` above every other window (topmost for a moment, then normal again so it does
    /// not stay pinned) and gives it the keyboard focus. No input is sent.
    pub fn bring_to_front(h: isize) {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            AllowSetForegroundWindow, BringWindowToTop, SetWindowPos, ASFW_ANY, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW,
        };
        let w = h as HWND;
        unsafe {
            AllowSetForegroundWindow(ASFW_ANY);
            SetWindowPos(w, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
            SetWindowPos(w, HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
            BringWindowToTop(w);
            SetForegroundWindow(w);
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn shell_execute(file: &str, dir: Option<&str>, _admin: bool) -> Result<(), String> {
        let mut c = std::process::Command::new(file);
        if let Some(d) = dir {
            c.current_dir(d);
        }
        c.spawn().map(|_| ()).map_err(|e| e.to_string())
    }
    pub fn open(target: &str) -> bool {
        std::process::Command::new("xdg-open").arg(target).spawn().is_ok()
    }
    pub fn is_elevated() -> bool {
        false
    }
    pub fn relaunch_elevated(_params: &str) -> Result<bool, String> {
        Err("only on Windows".into())
    }
    pub fn process_running(exe_name: &str) -> bool {
        std::process::Command::new("pgrep").arg("-f").arg(exe_name).output().map(|o| o.status.success()).unwrap_or(false)
    }
    pub fn show_window(_hwnd: isize, _show: bool) {}
    pub fn raise_dialogs_during<T>(f: impl FnOnce() -> T) -> T {
        f()
    }
    pub fn restore_window(_hwnd: isize) {}
    pub struct InstanceGuard;
    impl InstanceGuard {
        pub fn on_show(&self, _f: impl Fn() + Send + 'static) {}
    }
    pub fn acquire_instance(_wait_ms: u64) -> Option<InstanceGuard> {
        Some(InstanceGuard)
    }
    pub fn ping_instance() -> bool {
        false
    }
}

pub use imp::*;

#[cfg(all(test, windows))]
mod tests {
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, MessageBoxW, MB_OK, WM_CLOSE};

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    /// A dialog box that opens without an owner while the guarded call runs (like Windows'
    /// certificate warning) is put in front of a window that was on top before it.
    #[test]
    #[ignore = "shows a message box on the desktop for a moment; run with --ignored"]
    fn a_dialog_opened_during_the_call_comes_to_the_front() {
        let title = format!("denia raise test {}", std::process::id());
        let t = title.clone();
        let (found, raised) = super::raise_dialogs_counted(move || {
            let box_thread = std::thread::spawn(move || {
                let (text, cap) = (wide("raise test"), wide(&t));
                unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), cap.as_ptr(), MB_OK) };
            });
            let cap = wide(&title);
            let mut h = std::ptr::null_mut();
            for _ in 0..50 {
                h = unsafe { FindWindowW(std::ptr::null(), cap.as_ptr()) };
                if !h.is_null() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            assert!(!h.is_null(), "the test box did not open");
            std::thread::sleep(std::time::Duration::from_millis(500));
            let found = super::dialogs().contains(&(h as isize));
            // close it with a window message (no input)
            unsafe { PostMessageW(h, WM_CLOSE, 0, 0) };
            let _ = box_thread.join();
            found
        });
        assert!(found, "the box was not seen as a dialog of this process");
        assert_eq!(raised, 1, "the box was not brought to the front");
    }
}
