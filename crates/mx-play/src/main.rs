//! Plays a project or a video in a window.
//!
//!     cargo run --release -p mx-play -- project.json|video.mp4... [--fps 30] [--layers 1] [--proxy 540] [--auto] [--timing]
//!
//! Several videos are shown as layers, taken in turn if `--layers` is higher than their number, and heard together.
//! `--proxy` plays video taller than that from small copies, which are kept for next time. Missing copies are made
//! while playing, or before it with `--auto`, so that what is measured is one thing.
//! `--timing` also says where the time goes. It waits for the GPU after every frame, which slows playing somewhat.
//!
//! Space plays and pauses, J K L shuttle, the arrows step a frame, Home goes to the start. `--auto` plays once
//! and closes. The window title and the last line printed give the frames shown and dropped.

use mx_audio::clock::{State, Transport};
use mx_audio::mix::mixdown;
use mx_media::{probe, Media, Tools};
use mx_model::Project;
use mx_play::{fit, Clock, Pacer};
use mx_render::scene::{artboard, Options};
use mx_render::{Gpu, Picture, Screen};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

struct View {
    window: Arc<Window>,
    gpu: Gpu,
    screen: Screen,
    picture: Option<Picture>,
}

struct App {
    project: Project,
    media: Media,
    mix: Arc<mx_audio::Stereo>,
    duration: f64,
    fps: f64,
    auto: bool,
    clock: Clock,
    pacer: Pacer,
    view: Option<View>,
    ticked: Instant,
    /// Time spent drawing while playing, and how many frames that was.
    drawing: (Duration, u32),
    reported: Vec<String>,
    failed: Option<String>,
    /// When the sound device was last looked at.
    looked: Instant,
    /// When a frame with an old picture in it was last drawn.
    retried: Instant,
    /// Proxies still being made.
    proxying: usize,
    timing: Option<Timing>,
}

/// Sums over the frames drawn while playing.
#[derive(Default)]
struct Timing {
    decode: Duration,
    upload: Duration,
    cpu: Duration,
    gpu: Duration,
    show: Duration,
}

impl App {
    fn frame(&mut self) -> Result<(), String> {
        let elapsed = std::mem::replace(&mut self.ticked, Instant::now()).elapsed();
        let t = self.clock.now(elapsed.as_secs_f64());
        let mut lost = false;
        if let Some(why) = self.clock.error() {
            eprintln!("sound device lost: {why}");
            lost = true;
        } else if self.looked.elapsed() >= Duration::from_secs(1) {
            self.looked = Instant::now();
            lost = self.clock.moved();
        }
        if lost {
            // Carry on as before, on whatever device there is now.
            let (clock, silent) = Clock::open(self.clock.transport(), self.mix.clone());
            self.clock = clock;
            match silent {
                Some(why) => eprintln!("no sound: {why}"),
                None => eprintln!("sound device opened again: {}", self.clock.device().unwrap_or("unnamed")),
            }
        }
        self.watch_proxies();
        let playing = self.clock.state() == State::Playing;
        let Some(view) = &mut self.view else { return Ok(()) };
        // The end has no frame of its own.
        let t = t.min((self.duration - 1.0 / self.fps).max(0.0));
        // A late picture is worth looking for again soon, but not in a tight loop.
        if self.retried.elapsed() < Duration::from_millis(10) {
            return Ok(());
        }
        let Some(frame) = self.pacer.due(t, self.fps, playing) else {
            return Ok(());
        };
        let (width, height) = fit(artboard(&self.project), view.screen.size());
        self.media.take_wait();
        view.gpu.take_upload_time();
        let start = Instant::now();
        let (picture, skipped) = view.gpu.draw(
            &self.project,
            frame as f64 / self.fps,
            width,
            height,
            Options::default(),
            &self.media,
        )?;
        let drawn = start.elapsed();
        if self.timing.is_some() {
            view.gpu.wait()?;
        }
        let finished = start.elapsed();
        if !view.gpu.show(&mut view.screen, &picture)? {
            self.pacer.redraw();
        }
        if playing {
            self.drawing.0 += start.elapsed();
            self.drawing.1 += 1;
            if let Some(sum) = &mut self.timing {
                let (decode, upload) = (self.media.take_wait(), view.gpu.take_upload_time());
                sum.decode += decode;
                sum.upload += upload;
                sum.cpu += drawn.saturating_sub(decode + upload);
                sum.gpu += finished - drawn;
                sum.show += start.elapsed() - finished;
            }
        }
        if self.media.take_stale() {
            self.pacer.stale(playing);
            self.retried = Instant::now();
        }
        view.picture = Some(picture);
        for what in skipped {
            if !self.reported.contains(&what) {
                eprintln!("not drawn: {what}");
                self.reported.push(what);
            }
        }
        view.window.set_title(&format!(
            "Mooxel  {:.2} s  shown {}  dropped {}  late {}{}",
            frame as f64 / self.fps,
            self.pacer.shown,
            self.pacer.dropped,
            self.pacer.late,
            match self.proxying {
                0 => String::new(),
                n => format!("  making {n} proxies"),
            }
        ));
        Ok(())
    }

    fn watch_proxies(&mut self) {
        let left = self.media.proxies_pending();
        if left == self.proxying {
            return;
        }
        self.proxying = left;
        for why in self.media.take_proxy_errors() {
            eprintln!("no proxy: {why}");
        }
        if left == 0 {
            println!("{} proxies in use", self.media.proxies());
            // Show the paused frame from the new copy.
            self.pacer.stale(false);
        }
    }

    fn key(&mut self, key: &Key, down: bool, repeat: bool) {
        let step = 1.0 / self.fps;
        let letter = match key {
            Key::Character(c) => c.to_lowercase(),
            _ => String::new(),
        };
        if letter == "k" {
            if !repeat {
                self.clock.control(|c| c.k(down));
            }
            return;
        }
        if !down {
            return;
        }
        match key {
            Key::Named(NamedKey::Space) if !repeat => {
                if self.clock.state() == State::Paused {
                    self.clock.control(Transport::play);
                } else {
                    self.clock.control(Transport::pause);
                }
            }
            Key::Named(NamedKey::Home) => self.clock.control(|c| c.seek(0.0)),
            Key::Named(named @ (NamedKey::ArrowLeft | NamedKey::ArrowRight)) => {
                let by = if *named == NamedKey::ArrowLeft { -step } else { step };
                self.clock.control(|c| {
                    c.pause();
                    c.seek(c.time() + by);
                });
            }
            _ if letter == "j" => self.clock.control(Transport::j),
            _ if letter == "l" => self.clock.control(Transport::l),
            _ => {}
        }
    }

    fn fail(&mut self, events: &ActiveEventLoop, why: String) {
        self.failed = Some(why);
        events.exit();
    }

    fn open(&mut self, events: &ActiveEventLoop) -> Result<(), String> {
        let board = artboard(&self.project);
        let (w, h) = fit(board, (1280, 800));
        let attributes = Window::default_attributes()
            .with_title("Mooxel")
            .with_inner_size(LogicalSize::new(w, h));
        let window = Arc::new(events.create_window(attributes).map_err(|e| e.to_string())?);
        let size = window.inner_size();
        let (gpu, screen) = Gpu::with_window(window.clone(), size.width, size.height)?;
        println!("GPU: {} ({:?})", gpu.adapter.name, gpu.adapter.backend);
        // The first frame compiles the shaders, so draw it before the clock starts.
        let (width, height) = fit(board, screen.size());
        gpu.draw(&self.project, 0.0, width, height, Options::default(), &self.media)?;
        self.media.take_wait();
        gpu.take_upload_time();
        self.view = Some(View {
            window,
            gpu,
            screen,
            picture: None,
        });
        self.ticked = Instant::now();
        if self.auto {
            self.clock.control(Transport::play);
        }
        Ok(())
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.view.is_none() {
            if let Err(why) = self.open(events) {
                self.fail(events, why);
            }
        }
    }

    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => events.exit(),
            WindowEvent::Resized(size) => {
                if let Some(view) = &mut self.view {
                    view.gpu.resize(&mut view.screen, size.width, size.height);
                    self.pacer.redraw();
                }
            }
            WindowEvent::RedrawRequested => {
                if let Some(view) = &mut self.view {
                    if let Some(picture) = &view.picture {
                        if let Err(why) = view.gpu.show(&mut view.screen, picture) {
                            self.fail(events, why);
                        }
                    }
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                self.key(&event.logical_key, event.state == ElementState::Pressed, event.repeat);
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        if let Err(why) = self.frame() {
            return self.fail(events, why);
        }
        if self.auto && self.view.is_some() && self.clock.state() == State::Paused {
            events.exit();
        }
        // Look again soon: often enough for any frame rate, without keeping a core busy.
        events.set_control_flow(ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(2)));
    }
}

fn base64(bytes: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (u32::from(c[0]) << 16) | (u32::from(*c.get(1).unwrap_or(&0)) << 8) | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            s.push(if i <= c.len() {
                T[(n >> (18 - 6 * i) & 63) as usize] as char
            } else {
                '='
            });
        }
    }
    s
}

/// A project file, or one made to show videos in `layers` layers.
fn load(tools: &Tools, paths: &[PathBuf], layers: usize) -> Result<Project, String> {
    let first = paths.first().ok_or("give a project (.json) or video files")?;
    let named = |path: &Path, e: std::io::Error| format!("{}: {e}", path.display());
    let is_project = |path: &Path| path.extension().is_some_and(|e| e.eq_ignore_ascii_case("json"));
    if paths.iter().any(|p| is_project(p)) {
        if paths.len() > 1 {
            return Err("give one project, or videos only".into());
        }
        let text = std::fs::read_to_string(first).map_err(|e| named(first, e))?;
        return mx_import::import(&text).map_err(|e| e.to_string());
    }
    let layers = layers.max(paths.len());
    let mut duration = 0.0_f64;
    let mut assets = Vec::new();
    for (i, path) in paths.iter().enumerate() {
        let info = probe(tools, path)?;
        let length = info.duration;
        if !info.has_audio {
            eprintln!("{}: no sound track", path.display());
        }
        if length <= 0.0 {
            return Err(format!("{}: the file has no known length", path.display()));
        }
        // Shorter videos loop until the longest ends.
        duration = duration.max(length);
        let url = format!(
            "data:video/mp4;base64,{}",
            base64(&std::fs::read(path).map_err(|e| named(path, e))?)
        );
        assets.push(json!({"id": format!("s{i}"), "name": "video", "kind": "video", "data": url}));
    }
    let document = |board: [f64; 2], assets: &[serde_json::Value]| {
        let list: Vec<_> = (0..layers)
            .map(|i| {
                // One layer fills the canvas. Several are half size, each stepped right and down.
                let [w, h] = board.map(|v| if layers > 1 { v / 2.0 } else { v });
                let step = i as f64 / layers as f64;
                let css = format!("left:{}px;top:{}px;width:{w}px;height:{h}px", step * w, step * h);
                // Each video is heard once, however many layers show it.
                let muted = if i < paths.len() { "0" } else { "1" };
                let media = json!({"kind": "video", "data": {"assetId": format!("s{}", i % paths.len()), "vMuted": muted}});
                json!({"id": format!("v{i}"), "type": "image", "css": css, "media": media})
            })
            .collect();
        // Only clips on the timeline are heard. Each one spans all of it: a row is as wide as the whole.
        let rows: Vec<_> = std::iter::once("row-bg".to_string())
            .chain((0..layers).map(|i| format!("row-v{i}")))
            .map(|id| json!({"id": id, "left": "0px", "width": "1000px"}))
            .collect();
        let doc = json!({"schema": "mooxel.project", "version": 1, "assets": assets,
            "doc": {"v": 1, "duration": duration, "ratio": "16:9 — 1920×1080",
                "bg": {"mode": "solid", "color": "#000000"}, "p1": {}, "layers": list, "state": {"c": rows}}});
        mx_import::import(&doc.to_string()).map_err(|e| e.to_string())
    };
    // The canvas is measured in the editor's CSS pixels, which only the project can say.
    let board = artboard(&document([1.0, 1.0], &[])?);
    document(board, &assets)
}

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let (mut paths, mut fps, mut layers, mut auto) = (Vec::new(), 30.0_f64, 1, false);
    let (mut proxy, mut timing) = (None, false);
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(format!("{arg} needs a number"));
        match arg.as_str() {
            "--fps" => fps = value()?.parse().map_err(|_| "--fps needs a number")?,
            "--layers" => layers = value()?.parse().map_err(|_| "--layers needs a whole number")?,
            "--proxy" => proxy = Some(value()?.parse().map_err(|_| "--proxy needs a height in pixels")?),
            "--auto" => auto = true,
            "--timing" => timing = true,
            _ if arg.starts_with("--") => return Err(format!("unknown option {arg}")),
            _ => paths.push(PathBuf::from(arg)),
        }
    }
    if !(fps > 0.0 && fps <= 240.0) {
        return Err("--fps must be between 0 and 240".into());
    }
    let tools = Tools::find()?;
    let project = load(&tools, &paths, layers)?;
    let duration = project.duration.as_ref().and_then(|d| d.as_f64()).unwrap_or(0.0);
    if duration <= 0.0 {
        return Err("the project has no duration".into());
    }
    let mut media = match proxy {
        Some(height) if auto => {
            println!("making proxies...");
            let media = Media::with_proxies(&tools, &project, height)?;
            println!("{} in use", media.proxies());
            media
        }
        Some(height) => Media::with_background_proxies(&tools, &project, height)?,
        None => Media::new(&tools, &project)?,
    };
    media.set_live(true);
    let proxying = media.proxies_pending();
    if proxying > 0 {
        println!("making {proxying} proxies while playing");
    }
    for (what, why) in &media.problems {
        eprintln!("{what:?}: {why}");
    }
    let mix = Arc::new(mixdown(&project, &media, 0.0, duration, false)?.audio);
    let (clock, silent) = Clock::open(Transport::new(duration, fps), mix.clone());
    if let Some(why) = silent {
        eprintln!("no sound: {why}");
    }
    let mut app = App {
        project,
        media,
        mix,
        duration,
        fps,
        auto,
        clock,
        pacer: Pacer::default(),
        view: None,
        ticked: Instant::now(),
        drawing: (Duration::ZERO, 0),
        reported: Vec::new(),
        failed: None,
        looked: Instant::now(),
        retried: Instant::now(),
        proxying,
        timing: timing.then(Timing::default),
    };
    let events = EventLoop::new().map_err(|e| e.to_string())?;
    events.run_app(&mut app).map_err(|e| e.to_string())?;
    if let Some(why) = app.failed {
        return Err(why);
    }
    let ms = app.drawing.0.as_secs_f64() * 1000.0 / f64::from(app.drawing.1.max(1));
    println!(
        "shown {}, dropped {}, late {}, {ms:.1} ms to draw a frame{}",
        app.pacer.shown,
        app.pacer.dropped,
        app.pacer.late,
        app.view
            .as_ref()
            .and_then(|v| v.picture.as_ref())
            .map(|p| format!(" at {}x{}", p.size().0, p.size().1))
            .unwrap_or_default()
    );
    if let Some(sum) = app.timing {
        let each = |d: Duration| d.as_secs_f64() * 1000.0 / f64::from(app.drawing.1.max(1));
        println!(
            "per frame: decode wait {:.1} ms, upload {:.1} ms, other CPU {:.1} ms, GPU {:.1} ms, show {:.1} ms",
            each(sum.decode),
            each(sum.upload),
            each(sum.cpu),
            each(sum.gpu),
            each(sum.show)
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Skipped where FFmpeg is missing, unless `MOOXEL_REQUIRE_FFMPEG` is set.
    #[test]
    fn videos_given_on_the_command_line_are_heard() {
        let tools = match Tools::find() {
            Ok(tools) => tools,
            Err(e) => {
                assert!(std::env::var_os("MOOXEL_REQUIRE_FFMPEG").is_none(), "{e}");
                return eprintln!("SKIPPED: {e}");
            }
        };
        let folder = std::env::temp_dir().join(format!("mx-play-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let make = |name: &str, sound: bool| {
            let path = folder.join(name);
            let mut command = std::process::Command::new(&tools.ffmpeg);
            command.args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=black:s=64x36:r=25:d=1"]);
            if sound {
                command.args(["-f", "lavfi", "-i", "sine=frequency=440:duration=1"]);
            }
            assert!(command.arg(&path).status().unwrap().success(), "ffmpeg could not make {name}");
            path
        };
        let (with, without) = (make("with.mp4", true), make("without.mp4", false));
        let loudest = |paths: &[PathBuf], layers: usize| {
            let project = load(&tools, paths, layers).unwrap();
            let media = Media::new(&tools, &project).unwrap();
            let mix = mixdown(&project, &media, 0.0, 1.0, false).unwrap().audio;
            mix.left.iter().fold(0.0_f32, |peak, v| peak.max(v.abs()))
        };
        let one = loudest(std::slice::from_ref(&with), 1);
        assert!(one > 0.05, "one video: {one}");
        // Copies of one video are not added on top of each other.
        let copies = loudest(std::slice::from_ref(&with), 8);
        assert!((copies - one).abs() < 1e-3, "eight copies: {copies} != {one}");
        // A first video without sound does not silence the second.
        let second = loudest(&[without, with], 8);
        assert!(second > 0.05, "second video: {second}");
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
