//! Plays a project or a video in a window.
//!
//!     cargo run --release -p mx-play -- project.json|video.mp4 [--fps 30] [--layers 1] [--proxy 540] [--auto]
//!
//! `--proxy` first makes small copies of video taller than that, and plays from them.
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
use std::path::Path;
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
}

impl App {
    fn frame(&mut self) -> Result<(), String> {
        let elapsed = std::mem::replace(&mut self.ticked, Instant::now()).elapsed();
        let t = self.clock.now(elapsed.as_secs_f64());
        if let Some(why) = self.clock.error() {
            eprintln!("sound device lost: {why}");
            // Carry on where it was, on whatever device there is now.
            let mut transport = Transport::new(self.duration, self.fps);
            transport.seek(t);
            self.clock = Clock::open(transport, self.mix.clone()).0;
        }
        let playing = self.clock.state() == State::Playing;
        let Some(view) = &mut self.view else { return Ok(()) };
        // The end has no frame of its own.
        let t = t.min((self.duration - 1.0 / self.fps).max(0.0));
        let Some(frame) = self.pacer.due(t, self.fps, playing) else {
            return Ok(());
        };
        let (width, height) = fit(artboard(&self.project), view.screen.size());
        let start = Instant::now();
        let (picture, skipped) = view.gpu.draw(
            &self.project,
            frame as f64 / self.fps,
            width,
            height,
            Options::default(),
            &self.media,
        )?;
        if !view.gpu.show(&mut view.screen, &picture)? {
            self.pacer.redraw();
        }
        if playing {
            self.drawing.0 += start.elapsed();
            self.drawing.1 += 1;
        }
        view.picture = Some(picture);
        for what in skipped {
            if !self.reported.contains(&what) {
                eprintln!("not drawn: {what}");
                self.reported.push(what);
            }
        }
        view.window.set_title(&format!(
            "Mooxel  {:.2} s  shown {}  dropped {}",
            frame as f64 / self.fps,
            self.pacer.shown,
            self.pacer.dropped
        ));
        Ok(())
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

/// A project file, or one made to show a video `layers` times.
fn load(tools: &Tools, path: &Path, layers: usize) -> Result<Project, String> {
    let named = |e: std::io::Error| format!("{}: {e}", path.display());
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("json")) {
        let text = std::fs::read_to_string(path).map_err(named)?;
        return mx_import::import(&text).map_err(|e| e.to_string());
    }
    let duration = probe(tools, path)?.duration;
    if duration <= 0.0 {
        return Err("the file has no known length".into());
    }
    let url = format!("data:video/mp4;base64,{}", base64(&std::fs::read(path).map_err(named)?));
    let document = |board: [f64; 2]| {
        let list: Vec<_> = (0..layers.max(1))
            .map(|i| {
                // One layer fills the canvas. Several are half size, each stepped right and down.
                let [w, h] = board.map(|v| if layers > 1 { v / 2.0 } else { v });
                let step = i as f64 / layers.max(1) as f64;
                let css = format!("left:{}px;top:{}px;width:{w}px;height:{h}px", step * w, step * h);
                let muted = if i == 0 { "0" } else { "1" };
                let media = json!({"kind": "video", "data": {"assetId": "s", "vMuted": muted}});
                json!({"id": format!("v{i}"), "type": "image", "css": css, "media": media})
            })
            .collect();
        let doc = json!({"schema": "mooxel.project", "version": 1,
            "assets": [{"id": "s", "name": "video", "kind": "video", "data": url}],
            "doc": {"v": 1, "duration": duration, "ratio": "16:9 — 1920×1080",
                "bg": {"mode": "solid", "color": "#000000"}, "p1": {}, "layers": list, "state": {}}});
        mx_import::import(&doc.to_string()).map_err(|e| e.to_string())
    };
    // The canvas is measured in the editor's CSS pixels, which only the project can say.
    let board = artboard(&document([1.0, 1.0])?);
    document(board)
}

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let (mut path, mut fps, mut layers, mut auto) = (None, 30.0_f64, 1, false);
    let mut proxy = None;
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(format!("{arg} needs a number"));
        match arg.as_str() {
            "--fps" => fps = value()?.parse().map_err(|_| "--fps needs a number")?,
            "--layers" => layers = value()?.parse().map_err(|_| "--layers needs a whole number")?,
            "--proxy" => proxy = Some(value()?.parse().map_err(|_| "--proxy needs a height in pixels")?),
            "--auto" => auto = true,
            _ => path = Some(arg),
        }
    }
    if !(fps > 0.0 && fps <= 240.0) {
        return Err("--fps must be between 0 and 240".into());
    }
    let path = path.ok_or("give a project (.json) or a video file")?;
    let tools = Tools::find()?;
    let project = load(&tools, Path::new(&path), layers)?;
    let duration = project.duration.as_ref().and_then(|d| d.as_f64()).unwrap_or(0.0);
    if duration <= 0.0 {
        return Err("the project has no duration".into());
    }
    let media = match proxy {
        Some(height) => {
            println!("making proxies...");
            let media = Media::with_proxies(&tools, &project, height)?;
            println!("{} made", media.proxies());
            media
        }
        None => Media::new(&tools, &project)?,
    };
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
    };
    let events = EventLoop::new().map_err(|e| e.to_string())?;
    events.run_app(&mut app).map_err(|e| e.to_string())?;
    if let Some(why) = app.failed {
        return Err(why);
    }
    let ms = app.drawing.0.as_secs_f64() * 1000.0 / f64::from(app.drawing.1.max(1));
    println!(
        "shown {}, dropped {}, {ms:.1} ms to draw a frame",
        app.pacer.shown, app.pacer.dropped
    );
    Ok(())
}
