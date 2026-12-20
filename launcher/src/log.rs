//! The launcher's log.

use std::collections::VecDeque;
use std::io::Write;
use std::sync::{mpsc, Mutex};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Level {
    Info,
    Success,
    Warn,
    Error,
}

#[derive(Clone, Debug)]
pub struct Line {
    pub time: String,
    pub msg: String,
    pub level: Level,
}

pub struct Log {
    lines: Mutex<VecDeque<Line>>,
    /// Bumped on every change so the UI knows when to scroll.
    pub gen: std::sync::atomic::AtomicU64,
    repaint: Mutex<Option<egui::Context>>,
    /// File writes run on a background thread so the UI never waits on disk.
    file_tx: Mutex<Option<mpsc::Sender<String>>>,
}

const MAX: usize = 2000;

impl Log {
    pub fn new() -> Log {
        Log { lines: Mutex::new(VecDeque::new()), gen: 0.into(), repaint: Mutex::new(None), file_tx: Mutex::new(None) }
    }
    /// Also writes every line to `path` (started fresh each run), including the lines so far.
    /// The file is written on a background thread so push() never blocks the UI.
    pub fn set_file(&self, path: &std::path::Path) {
        let prelude: String = self.lines.lock().unwrap().iter().map(|l| format!("{} [{:?}] {}\n", l.time, l.level, l.msg)).collect();
        let (tx, rx) = mpsc::channel::<String>();
        let path = path.to_path_buf();
        let _ = std::thread::Builder::new().name("denia-log-file".into()).spawn(move || {
            let Ok(mut f) = std::fs::File::create(&path) else { return };
            let _ = f.write_all(prelude.as_bytes());
            let mut n = 0u32;
            while let Ok(line) = rx.recv() {
                let _ = writeln!(f, "{line}");
                n += 1;
                if n % 16 == 0 {
                    let _ = f.flush();
                }
            }
            let _ = f.flush();
        });
        *self.file_tx.lock().unwrap() = Some(tx);
    }
    pub fn set_ctx(&self, ctx: egui::Context) {
        *self.repaint.lock().unwrap() = Some(ctx);
    }
    pub fn push(&self, msg: impl Into<String>, level: Level) {
        let time = chrono::Local::now().format("%-I:%M:%S %p").to_string();
        let msg = msg.into();
        eprintln!("[{level:?}] {msg}");
        {
            let mut l = self.lines.lock().unwrap();
            l.push_back(Line { time: time.clone(), msg: msg.clone(), level });
            while l.len() > MAX {
                l.pop_front();
            }
        }
        if let Some(tx) = self.file_tx.lock().unwrap().as_ref() {
            let _ = tx.send(format!("{time} [{level:?}] {msg}"));
        }
        self.gen.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if let Some(c) = self.repaint.lock().unwrap().as_ref() {
            c.request_repaint();
        }
    }
    pub fn info(&self, m: impl Into<String>) {
        self.push(m, Level::Info)
    }
    pub fn ok(&self, m: impl Into<String>) {
        self.push(m, Level::Success)
    }
    pub fn warn(&self, m: impl Into<String>) {
        self.push(m, Level::Warn)
    }
    pub fn err(&self, m: impl Into<String>) {
        self.push(m, Level::Error)
    }
    pub fn clear(&self) {
        self.lines.lock().unwrap().clear();
        self.gen.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    pub fn snapshot(&self) -> Vec<Line> {
        self.lines.lock().unwrap().iter().cloned().collect()
    }
}

/// Removes ANSI colour codes.
pub fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\u{1b}' {
            if it.peek() == Some(&'[') {
                it.next();
                while let Some(&n) = it.peek() {
                    it.next();
                    if ('@'..='~').contains(&n) {
                        break;
                    }
                }
            }
            continue;
        }
        if c != '\r' {
            out.push(c);
        }
    }
    out
}

/// Sends log records from the libraries the launcher uses into the launcher log.
pub struct Bridge(pub std::sync::Arc<Log>);

const NOISY: &[&str] = &["hyper", "h2", "reqwest", "rustls", "tokio", "mio", "tower", "want", "notify", "tracing", "eframe", "egui", "winit", "glutin", "naga", "wgpu", "sctk", "zbus", "calloop", "arboard", "rfd", "ureq", "cookie_store", "axum::rejection", "html5ever", "selectors"];

impl log::Log for Bridge {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= log::Level::Info && !NOISY.iter().any(|n| m.target().starts_with(n))
    }
    fn log(&self, r: &log::Record) {
        if !self.enabled(r.metadata()) {
            return;
        }
        let level = match r.level() {
            log::Level::Error => Level::Error,
            log::Level::Warn => Level::Warn,
            _ => Level::Info,
        };
        self.0.push(strip_ansi(&r.args().to_string()), level);
    }
    fn flush(&self) {}
}

impl Bridge {
    pub fn install(log: std::sync::Arc<Log>) {
        if log::set_boxed_logger(Box::new(Bridge(log))).is_ok() {
            log::set_max_level(log::LevelFilter::Info);
        }
    }
}
