//! `--script "click 1156 18; wait 600; shot settings; type hello; key Enter; quit" --out DIR`
//! Feeds pointer and keyboard events straight into egui, so the real launcher can be driven
//! and photographed for checks without touching the desktop's mouse or focus.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub enum Step {
    Move(f32, f32),
    /// `scroll x y dy`: mouse wheel at x,y (negative dy scrolls down).
    Scroll(f32, f32, f32),
    Click(f32, f32),
    Wait(u64),
    Type(String),
    Key(egui::Key, bool),
    Shot(String),
    /// Writes frame-time numbers since the last `stat` (or start) to NAME.txt and resets them.
    Stat(String),
    Quit,
    /// `close`: what the window's X button does.
    Close,
    /// `tray open` / `tray quit`: what the tray menu items do.
    Tray(bool),
    /// `logclose`: unused.
    LogClose,
    /// `bgpause`: toggle the background GIF/video pause button.
    BgPause,
    /// `bgslide N`: show background item N (0-based).
    BgSlide(usize),
    /// `cmdlist` / `cmdlist show` / `cmdlist hide`: toggle or set the Commands list panel.
    CmdList(Option<bool>),
    /// `drop PATH|PATH`: files or folders dropped on the window (as Explorer would).
    Drop(Vec<PathBuf>),
    /// `launch`: the Start Game button.
    Launch,
}

pub struct Script {
    pub steps: VecDeque<Step>,
    pub out: PathBuf,
    until: Instant,
    /// Events for the next frames, one batch per frame (move, press, release).
    pending: VecDeque<Vec<egui::Event>>,
    pub want_shot: Option<String>,
    shot_sent: bool,
    quit: bool,
    /// Milliseconds spent in each frame's update since the last `stat`.
    frames: Vec<f32>,
    since: Instant,
    /// `logclose` step: unused.
    pub close_log: bool,
    pub bg_pause: bool,
    pub bg_slide: Option<usize>,
    /// `cmdlist` step: Some(None) toggles, Some(Some(open)) sets the list panel.
    pub cmd_list: Option<Option<bool>>,
    /// `launch` step: the UI starts the game like the Start Game button.
    pub launch: bool,
}

pub fn parse(src: &str, out: PathBuf) -> Script {
    let mut steps = VecDeque::new();
    for part in src.split(';') {
        let part = part.trim();
        let (cmd, rest) = part.split_once(' ').unwrap_or((part, ""));
        let nums: Vec<f32> = rest.split_whitespace().filter_map(|n| n.parse().ok()).collect();
        let st = match cmd {
            "move" if nums.len() == 2 => Step::Move(nums[0], nums[1]),
            "scroll" if nums.len() == 3 => Step::Scroll(nums[0], nums[1], nums[2]),
            "click" if nums.len() == 2 => Step::Click(nums[0], nums[1]),
            "wait" => Step::Wait(rest.trim().parse().unwrap_or(300)),
            "type" => Step::Type(rest.to_string()),
            // `key ctrl+S`: with Ctrl (Command on macOS)
            "key" => {
                let (ctrl, name) = match rest.trim().strip_prefix("ctrl+") {
                    Some(n) => (true, n),
                    None => (false, rest.trim()),
                };
                match egui::Key::from_name(name) {
                    Some(k) => Step::Key(k, ctrl),
                    None => continue,
                }
            }
            "shot" => Step::Shot(rest.trim().to_string()),
            "stat" => Step::Stat(rest.trim().to_string()),
            "quit" => Step::Quit,
            "close" => Step::Close,
            "tray" => Step::Tray(rest.trim() == "quit"),
            "logclose" => Step::LogClose,
            "bgpause" => Step::BgPause,
            "bgslide" => Step::BgSlide(rest.trim().parse().unwrap_or(0)),
            "cmdlist" => Step::CmdList(match rest.trim() {
                "hide" | "0" | "off" | "close" => Some(false),
                "show" | "1" | "on" | "open" => Some(true),
                _ => None,
            }),
            "drop" => Step::Drop(rest.split('|').map(|p| PathBuf::from(p.trim())).filter(|p| !p.as_os_str().is_empty()).collect()),
            "launch" => Step::Launch,
            _ => continue,
        };
        steps.push_back(st);
    }
    Script { steps, out, until: Instant::now() + Duration::from_millis(1500), pending: VecDeque::new(), want_shot: None, shot_sent: false, quit: false, frames: Vec::new(), since: Instant::now(), close_log: false, bg_pause: false, bg_slide: None, cmd_list: None, launch: false }
}

impl Script {
    /// Called from `raw_input_hook` every frame.
    pub fn feed(&mut self, raw: &mut egui::RawInput) {
        if let Some(mut batch) = self.pending.pop_front() {
            raw.events.append(&mut batch);
            return;
        }
        if self.want_shot.is_some() || Instant::now() < self.until {
            return;
        }
        let Some(step) = self.steps.pop_front() else { return };
        let pressed = |pos: egui::Pos2, down: bool| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: down,
            modifiers: Default::default(),
        };
        let gap = Duration::from_millis(120);
        match step {
            Step::Move(x, y) => {
                raw.events.push(egui::Event::PointerMoved(egui::pos2(x, y)));
                self.until = Instant::now() + gap;
            }
            Step::Scroll(x, y, dy) => {
                raw.events.push(egui::Event::PointerMoved(egui::pos2(x, y)));
                self.pending.push_back(vec![egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, dy), modifiers: Default::default() }]);
                self.until = Instant::now() + gap;
            }
            Step::Click(x, y) => {
                let p = egui::pos2(x, y);
                raw.events.push(egui::Event::PointerMoved(p));
                self.pending.push_back(vec![]);
                self.pending.push_back(vec![pressed(p, true)]);
                self.pending.push_back(vec![pressed(p, false)]);
                self.until = Instant::now() + gap;
            }
            Step::Wait(ms) => self.until = Instant::now() + Duration::from_millis(ms),
            Step::Type(t) => {
                raw.events.push(egui::Event::Text(t));
                self.until = Instant::now() + gap;
            }
            Step::Key(k, ctrl) => {
                let modifiers = if ctrl { egui::Modifiers::COMMAND } else { egui::Modifiers::NONE };
                raw.modifiers = modifiers;
                for down in [true, false] {
                    raw.events.push(egui::Event::Key { key: k, physical_key: None, pressed: down, repeat: false, modifiers });
                }
                self.until = Instant::now() + gap;
            }
            Step::Shot(name) => {
                self.want_shot = Some(name);
                self.shot_sent = false;
            }
            Step::Stat(name) => {
                self.write_stat(&name);
                self.until = Instant::now();
            }
            Step::Quit => self.quit = true,
            Step::Close => {
                raw.viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
                self.until = Instant::now() + gap;
                // A hidden window gets no frames, so `close; wait N; tray open|quit` runs the tray
                // step from a timer, the way the real tray's click handler does.
                let mut ms = 120;
                while let Some(Step::Wait(w)) = self.steps.front() {
                    ms += *w;
                    self.steps.pop_front();
                }
                if let Some(Step::Tray(quit)) = self.steps.front() {
                    let quit = *quit;
                    self.steps.pop_front();
                    let out = self.out.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_millis(ms));
                        Self::tray_step(&out, quit);
                    });
                }
            }
            Step::Tray(quit) => {
                Self::tray_step(&self.out, quit);
                self.until = Instant::now() + gap;
            }
            Step::LogClose => {
                self.close_log = true;
                self.until = Instant::now() + gap;
                let _ = std::fs::create_dir_all(&self.out);
                if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(self.out.join("script.txt")) {
                    use std::io::Write;
                    let _ = f.write_all(b"logclose -> requested\n");
                }
            }
            Step::BgPause => {
                self.bg_pause = true;
                self.until = Instant::now() + gap;
            }
            Step::BgSlide(i) => {
                self.bg_slide = Some(i);
                self.until = Instant::now() + gap;
            }
            Step::CmdList(v) => {
                self.cmd_list = Some(v);
                self.until = Instant::now() + gap;
            }
            Step::Drop(paths) => {
                for p in paths {
                    raw.dropped_files.push(egui::DroppedFile { path: Some(p), ..Default::default() });
                }
                self.until = Instant::now() + gap;
            }
            Step::Launch => {
                self.launch = true;
                self.until = Instant::now() + gap;
            }
        }
    }

    /// The script's `quit` step ran: close for real even in tray mode.
    pub fn quitting(&self) -> bool {
        self.quit
    }

    fn tray_step(out: &std::path::Path, quit: bool) {
        let done = crate::notify::tray_action(quit);
        let _ = std::fs::create_dir_all(out);
        let line = format!("tray {} -> {}\n", if quit { "quit" } else { "open" }, if done { "ok" } else { "no tray" });
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(out.join("script.txt")) {
            use std::io::Write;
            let _ = f.write_all(line.as_bytes());
        }
    }

    fn write_stat(&mut self, name: &str) {
        let mut v = std::mem::take(&mut self.frames);
        let secs = self.since.elapsed().as_secs_f32();
        self.since = Instant::now();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let n = v.len();
        let pct = |p: f32| if n == 0 { 0.0 } else { v[((n as f32 - 1.0) * p).round() as usize] };
        let avg = if n == 0 { 0.0 } else { v.iter().sum::<f32>() / n as f32 };
        let line = format!(
            "{name}: {n} frames in {secs:.1} s ({:.1} fps), update ms avg {avg:.2} median {:.2} p95 {:.2} max {:.2}\n",
            n as f32 / secs.max(0.001),
            pct(0.5),
            pct(0.95),
            pct(1.0)
        );
        let _ = std::fs::create_dir_all(&self.out);
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(self.out.join("frametimes.txt")) {
            let _ = f.write_all(line.as_bytes());
        }
    }

    /// Called at the end of each frame with the time the frame's update took: asks for and
    /// saves a pending screenshot.
    pub fn after_frame(&mut self, ctx: &egui::Context, update_ms: f32) {
        self.frames.push(update_ms);
        if self.quit {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if let Some(name) = self.want_shot.clone() {
            if !self.shot_sent {
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
                self.shot_sent = true;
            } else if let Some(img) = ctx.input(|i| i.events.iter().find_map(|e| if let egui::Event::Screenshot { image, .. } = e { Some(image.clone()) } else { None })) {
                let [w, h] = img.size;
                let mut buf = Vec::with_capacity(w * h * 4);
                for c in &img.pixels {
                    buf.extend_from_slice(&c.to_srgba_unmultiplied());
                }
                if let Some(rgba) = image::RgbaImage::from_raw(w as u32, h as u32, buf) {
                    let _ = std::fs::create_dir_all(&self.out);
                    let _ = rgba.save(self.out.join(format!("{name}.png")));
                }
                self.want_shot = None;
                self.until = Instant::now() + Duration::from_millis(50);
            }
        }
        ctx.request_repaint();
    }
}
