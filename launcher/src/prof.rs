//! Per-section UI timing for --profile-ui. Disabled unless start() is called.
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Instant;

pub struct Opts {
    pub gif: Option<PathBuf>,
}

pub static OPTS: std::sync::OnceLock<Opts> = std::sync::OnceLock::new();

struct Frame {
    t0: Instant,
    marks: Vec<(&'static str, f32)>,
}

struct State {
    out: PathBuf,
    left: u32,
    total: u32,
    cur: Option<Frame>,
    lines: Vec<String>,
}

static ST: Mutex<Option<State>> = Mutex::new(None);

pub fn start(out: PathBuf, frames: u32) {
    *ST.lock().unwrap() = Some(State { out, left: frames, total: frames, cur: None, lines: Vec::new() });
}

pub fn enabled() -> bool {
    OPTS.get().is_some()
}

pub fn gif_path() -> Option<PathBuf> {
    OPTS.get().and_then(|o| o.gif.clone())
}

pub fn begin_frame() {
    let mut g = ST.lock().unwrap();
    if let Some(s) = g.as_mut() {
        s.cur = Some(Frame { t0: Instant::now(), marks: Vec::new() });
    }
}

pub fn record(name: &'static str, ms: f32) {
    let mut g = ST.lock().unwrap();
    if let Some(s) = g.as_mut() {
        if let Some(f) = s.cur.as_mut() {
            f.marks.push((name, ms));
        }
    }
}

pub struct Span {
    name: &'static str,
    t0: Instant,
}

impl Drop for Span {
    fn drop(&mut self) {
        record(self.name, self.t0.elapsed().as_secs_f32() * 1000.0);
    }
}

pub fn span(name: &'static str) -> Span {
    Span { name, t0: Instant::now() }
}

/// Returns true when the requested number of frames have been written (caller should quit).
pub fn end_frame() -> bool {
    let mut g = ST.lock().unwrap();
    let Some(s) = g.as_mut() else { return false };
    let Some(f) = s.cur.take() else { return false };
    let total = f.t0.elapsed().as_secs_f32() * 1000.0;
    let n = s.total - s.left + 1;
    let mut line = format!("frame={n} total={total:.3}ms");
    for (name, ms) in &f.marks {
        line.push_str(&format!(" {name}={ms:.3}"));
    }
    s.lines.push(line);
    s.left = s.left.saturating_sub(1);
    if s.left == 0 {
        let _ = write_report(s);
        return true;
    }
    false
}

fn write_report(s: &State) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = s.out.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let skip = 20.min(s.lines.len() / 3).max(5).min(s.lines.len());
    let body = if s.lines.len() > skip { &s.lines[skip..] } else { &s.lines[..] };
    let mut sums: std::collections::BTreeMap<String, (f32, f32, u32)> = std::collections::BTreeMap::new();
    let mut tot = (0.0f32, 0.0f32, 0u32);
    for line in body {
        if let Some(rest) = line.split("total=").nth(1) {
            if let Some(ms) = rest.split("ms").next().and_then(|x| x.parse::<f32>().ok()) {
                tot.0 += ms;
                tot.1 = tot.1.max(ms);
                tot.2 += 1;
            }
        }
        for part in line.split_whitespace().skip(2) {
            if let Some((k, v)) = part.split_once('=') {
                if let Ok(ms) = v.parse::<f32>() {
                    let e = sums.entry(k.to_string()).or_insert((0.0, 0.0, 0));
                    e.0 += ms;
                    e.1 = e.1.max(ms);
                    e.2 += 1;
                }
            }
        }
    }
    let mut f = std::fs::File::create(&s.out)?;
    writeln!(f, "denia ui profile  frames={}  steady_skip={}  n={}", s.lines.len(), skip, tot.2)?;
    if tot.2 > 0 {
        writeln!(f, "TOTAL avg={:.3}ms max={:.3}ms", tot.0 / tot.2 as f32, tot.1)?;
    }
    for (k, (sum, max, n)) in &sums {
        writeln!(f, "  {k} avg={:.3}ms max={:.3}ms", sum / *n as f32, max)?;
    }
    writeln!(f, "--- raw ---")?;
    for line in &s.lines {
        writeln!(f, "{line}")?;
    }
    Ok(())
}