//! The engine's thread.

use crate::{lock, Command, Shared};
use mx_audio::clock::{State, Transport};
use mx_audio::mix::mixdown;
use mx_audio::Stereo;
use mx_media::{Media, Tools};
use mx_model::Project;
use mx_play::{fit, load, Clock, Pacer};
use mx_render::scene::{artboard, clips, Options};
use mx_render::Gpu;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const FPS: f64 = 30.0;
/// Videos taller than this are played from small copies.
const PROXY_HEIGHT: u32 = 1080;
/// Playing the large original while its copy is made stutters and takes the processor from the copying.
const PREPARING: &str = "Preparing the preview. You can play when it is ready.";

struct Open {
    project: Project,
    media: Media,
    mix: Arc<Stereo>,
    duration: f64,
    clock: Clock,
    pacer: Pacer,
    proxying: usize,
    reported: Vec<String>,
}

fn open(path: PathBuf, shared: &Mutex<Shared>) -> Result<Open, String> {
    let tools = Tools::find()?;
    let project = load(&tools, &[path], 1)?;
    let duration = project.duration.as_ref().and_then(|d| d.as_f64()).unwrap_or(0.0);
    if duration <= 0.0 {
        return Err("the project has no duration".into());
    }
    let mut media = Media::with_background_proxies(&tools, &project, PROXY_HEIGHT)?;
    media.set_live(true);
    let problems: Vec<String> = media.problems.iter().map(|(what, why)| format!("{what:?}: {why}")).collect();
    let mix = Arc::new(mixdown(&project, &media, 0.0, duration, false)?.audio);
    let (clock, silent) = Clock::open(Transport::new(duration, FPS), mix.clone());
    let mut shared = lock(shared);
    if let Some(why) = silent {
        shared.say(format!("No sound: {why}"));
    }
    if !problems.is_empty() {
        shared.say(problems.join("; "));
    }
    let proxying = media.proxies_pending();
    if proxying > 0 {
        shared.say(PREPARING);
    }
    Ok(Open {
        proxying,
        project,
        media,
        mix,
        duration,
        clock,
        pacer: Pacer::default(),
        reported: Vec::new(),
    })
}

/// The lines of `Shared::clips`. A layer without a row is shown all the way through.
fn timeline(project: &Project, duration: f64) -> String {
    let rows = clips(project);
    let line = |layer: &mx_model::Layer| {
        let (start, end) = rows.get(&layer.id).map_or((0.0, duration), |c| (c.start, c.end));
        let name = layer.name.as_deref().unwrap_or(&layer.id.0).replace(['\t', '\n', '\r'], " ");
        format!("{start:.3}\t{end:.3}\t{name}\n")
    };
    project.layers.iter().rev().map(line).collect()
}

/// Straight RGBA to premultiplied BGRA.
fn for_screen(pixels: &mut [u8]) {
    for p in pixels.as_chunks_mut::<4>().0 {
        let a = u16::from(p[3]);
        let by = |c: u8| ((u16::from(c) * a + 127) / 255) as u8;
        *p = [by(p[2]), by(p[1]), by(p[0]), p[3]];
    }
}

fn frame(gpu: &Gpu, open: &mut Open, area: (u32, u32), elapsed: f64, shared: &Mutex<Shared>) -> Result<(), String> {
    let t = open.clock.now(elapsed);
    let playing = open.clock.state() == State::Playing;
    {
        let mut shared = lock(shared);
        shared.status.time = t;
        shared.status.playing = u32::from(playing);
    }
    let left = open.media.proxies_pending();
    if left != open.proxying {
        open.proxying = left;
        let errors = open.media.take_proxy_errors();
        if left == 0 && errors.is_empty() {
            lock(shared).say("Preview ready.");
        }
        for why in errors {
            lock(shared).say(format!("No proxy: {why}"));
        }
        if left == 0 {
            open.pacer.stale(false);
        }
    }
    // The end has no frame of its own.
    let t = t.min((open.duration - 1.0 / FPS).max(0.0));
    let Some(number) = open.pacer.due(t, FPS, playing) else {
        return Ok(());
    };
    let (width, height) = fit(artboard(&open.project), area);
    let (picture, skipped) = gpu.draw(&open.project, number as f64 / FPS, width, height, Options::default(), &open.media)?;
    let mut drawn = gpu.read(&picture)?;
    for_screen(&mut drawn.rgba);
    if open.media.take_stale() {
        open.pacer.stale(playing);
    }
    let mut shared = lock(shared);
    shared.pixels = drawn.rgba;
    (shared.status.width, shared.status.height) = (drawn.width, drawn.height);
    shared.status.frame += 1;
    for what in skipped {
        if !open.reported.contains(&what) {
            shared.say(format!("Not drawn: {what}"));
            open.reported.push(what);
        }
    }
    Ok(())
}

pub(crate) fn run(inbox: &Receiver<Command>, shared: &Mutex<Shared>) {
    let gpu = match Gpu::new() {
        Ok(gpu) => gpu,
        Err(why) => {
            let mut shared = lock(shared);
            shared.status.busy = 0;
            return shared.say(format!("No usable GPU: {why}"));
        }
    };
    let mut current: Option<Open> = None;
    let mut area = (1280, 720);
    let mut ticked = Instant::now();
    let mut looked = Instant::now();
    loop {
        // Short enough for any frame rate, without keeping a core busy.
        let first = inbox.recv_timeout(Duration::from_millis(if current.is_some() { 2 } else { 50 }));
        let mut command = match first {
            Ok(command) => Some(command),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        while let Some(next) = command {
            match next {
                Command::Quit => return,
                Command::Open(path) => {
                    let opened = open(path.clone(), shared);
                    let mut status = lock(shared);
                    status.status.busy = 0;
                    match opened {
                        Ok(opened) => {
                            status.status.duration = opened.duration;
                            status.status.opened += 1;
                            status.clips = timeline(&opened.project, opened.duration);
                            current = Some(opened);
                        }
                        Err(why) => status.say(format!("Cannot open {}: {why}", path.display())),
                    }
                    ticked = Instant::now();
                }
                Command::Area(width, height) => {
                    area = (width.clamp(1, 3840), height.clamp(1, 2160));
                    if let Some(open) = &mut current {
                        open.pacer.redraw();
                    }
                }
                Command::PlayPause => {
                    if let Some(open) = &mut current {
                        if open.media.proxies_pending() > 0 {
                            lock(shared).say(PREPARING);
                            command = inbox.try_recv().ok();
                            continue;
                        }
                        let (paused, at_end) = (
                            open.clock.state() == State::Paused,
                            open.clock.now(0.0) >= open.duration - 1.0 / FPS,
                        );
                        open.clock.control(|c| {
                            if !paused {
                                return c.pause();
                            }
                            if at_end {
                                c.seek(0.0);
                            }
                            c.play();
                        });
                    }
                }
                Command::Seek(t) => {
                    if let Some(open) = &mut current {
                        open.clock.control(|c| c.seek(t));
                    }
                }
            }
            command = inbox.try_recv().ok();
        }
        let elapsed = std::mem::replace(&mut ticked, Instant::now()).elapsed().as_secs_f64();
        let Some(open) = &mut current else { continue };
        // Follow the sound device: it may be lost, or the default may change.
        let mut lost = open.clock.error().is_some();
        if !lost && looked.elapsed() >= Duration::from_secs(1) {
            looked = Instant::now();
            lost = open.clock.moved();
        }
        if lost {
            let why = open.clock.error();
            let (clock, silent) = Clock::open(open.clock.transport(), open.mix.clone());
            open.clock = clock;
            if let Some(why) = why.or(silent) {
                lock(shared).say(format!("Sound: {why}"));
            }
        }
        if let Err(why) = frame(&gpu, open, area, elapsed, shared) {
            lock(shared).say(why);
            // The same frame would fail again, so wait for the next command.
            current = None;
        }
    }
}
