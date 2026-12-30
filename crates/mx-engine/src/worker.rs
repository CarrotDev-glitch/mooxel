//! The engine's thread.

use crate::{lock, Command, Shared};
use mx_audio::clock::{State, Transport};
use mx_audio::mix::mixdown;
use mx_audio::Stereo;
use mx_media::{Media, Tools};
use mx_model::{Command as Change, Edit, Error, LayerId, Session, Trim};
use mx_play::{fit, load, Clock, Pacer};
use mx_render::media::MediaSource;
use mx_render::scene::{artboard, Options};
use mx_render::Gpu;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const FPS: f64 = 30.0;
/// Videos taller than this are played from small copies.
const PROXY_HEIGHT: u32 = 1080;
/// Playing the large original while its copy is made stutters and takes the processor from the copying.
const PREPARING: &str = "Preparing the preview. You can play when it is ready.";

/// Which state of the project this is, to know whether it is the saved one.
struct Versions {
    /// One number for each state reachable by undo and redo, oldest first.
    states: Vec<u64>,
    at: usize,
    newest: u64,
    saved: u64,
}

impl Versions {
    fn new() -> Self {
        Self {
            states: vec![0],
            at: 0,
            newest: 0,
            saved: 0,
        }
    }

    fn edit(&mut self) {
        self.newest += 1;
        self.states.truncate(self.at + 1);
        self.states.push(self.newest);
        self.at += 1;
    }

    fn unsaved(&self) -> bool {
        self.states[self.at] != self.saved
    }
}

struct Open {
    session: Session,
    versions: Versions,
    /// The project file, if there is one.
    file: Option<PathBuf>,
    /// `file` is as it was opened: keep a copy before writing over it.
    keep: bool,
    /// The last frame could not be drawn. Nothing more is drawn until the next command.
    stuck: bool,
    media: Media,
    mix: Arc<Stereo>,
    duration: f64,
    clock: Clock,
    pacer: Pacer,
    proxying: usize,
    reported: Vec<String>,
}

fn is_project(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("json"))
}

/// `path` with `.ext` added to its name.
fn with_added(path: &Path, ext: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".");
    name.push(ext);
    name.into()
}

/// Writes beside `path` and then renames, so that a failure leaves the old file whole.
fn write(path: &Path, text: &str) -> std::io::Result<()> {
    let temporary = with_added(path, "saving");
    let done = std::fs::File::create(&temporary)
        .and_then(|mut f| f.write_all(text.as_bytes()).and_then(|()| f.sync_all()))
        .and_then(|()| std::fs::rename(&temporary, path));
    if done.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    done
}

/// Saves to `to`, or to the project's own file.
fn save(open: &mut Open, to: Option<PathBuf>) -> Result<PathBuf, String> {
    let path = to.or_else(|| open.file.clone()).ok_or("choose where to save it")?;
    if !is_project(&path) {
        return Err("a project is saved as a .json file".into());
    }
    let text = mx_import::export(open.session.project())?.to_string();
    let original = open.keep && open.file.as_ref() == Some(&path) && path.exists();
    if original {
        std::fs::copy(&path, with_added(&path, "bak")).map_err(|e| format!("no backup copy: {e}"))?;
    }
    write(&path, &text).map_err(|e| e.to_string())?;
    // Saved elsewhere, the file that was opened has not been written over, and need not be kept any longer.
    open.keep = false;
    open.file = Some(path.clone());
    open.versions.saved = open.versions.states[open.versions.at];
    Ok(path)
}

/// Whether there is something to save and somewhere to save it.
fn saving(open: &Open, shared: &Mutex<Shared>) {
    let mut shared = lock(shared);
    shared.status.unsaved = u32::from(open.versions.unsaved());
    shared.status.has_file = u32::from(open.file.is_some());
}

fn open(path: PathBuf, shared: &Mutex<Shared>) -> Result<Open, String> {
    let tools = Tools::find()?;
    let file = is_project(&path).then(|| path.clone());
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
        session: Session::new(project),
        versions: Versions::new(),
        keep: file.is_some(),
        file,
        stuck: false,
        media,
        mix,
        duration,
        clock,
        pacer: Pacer::default(),
        reported: Vec::new(),
    })
}

/// The lines of `Shared::clips`. A layer without a row is shown all the way through, and cannot be trimmed.
fn timeline(open: &Open) -> String {
    let project = open.session.project();
    let rows = project.rows();
    // Clips split from one another share a lane.
    let mut lanes: Vec<String> = Vec::new();
    let line = |layer: &mx_model::Layer| {
        let track = project.track(&layer.id);
        let lane = lanes.iter().position(|t| *t == track).unwrap_or_else(|| {
            lanes.push(track);
            lanes.len() - 1
        });
        let times = layer
            .keys
            .iter()
            .flatten()
            .flat_map(|(_, keys)| keys)
            .filter_map(|k| k.time.as_f64());
        let keys = times.map(|t| format!("{t:.3}")).collect::<Vec<_>>().join(",");
        let row = rows.get(&layer.id);
        let (start, end) = row.map_or((0.0, open.duration), |r| (r.start, r.end));
        let limit = project.drag_limits(&layer.id, open.media.duration(&layer.id));
        let (low, high) = limit.map_or((start, end), |l| (l.start, l.end));
        let clean = |s: &str| s.replace(['\t', '\n', '\r'], " ");
        let (id, name) = (clean(&layer.id.0), clean(layer.name.as_deref().unwrap_or(&layer.id.0)));
        let trims = u8::from(row.is_some());
        let flag = |key: &str| {
            project
                .state("t", &LayerId("m".into()))
                .and_then(|m| m.get(&layer.id.0)?.get(key)?.as_bool())
        };
        let hidden = u8::from(flag("visible") == Some(false));
        let locked = u8::from(flag("locked") == Some(true));
        let media = layer.extra.get("media");
        let kind = match media.and_then(|m| m["kind"].as_str()) {
            Some("audio") => "a",
            Some("video") => "v",
            _ => "-",
        };
        let volume = media.and_then(|m| m["data"]["vVol"].as_str()?.parse::<f64>().ok()).unwrap_or(100.0);
        // The transitions at the start and the end as `length:id`; 0.00 where there is none.
        let transition = |kind: &str, own: &str| {
            let data = media.map(|m| &m["data"]);
            let name = data.and_then(|d| d[kind].as_str()).filter(|v| !v.is_empty() && *v != "none");
            let number = |key: &str| data.and_then(|d| d[key].as_str()?.parse::<f64>().ok()).filter(|v| *v > 0.0);
            match name {
                Some(name) => format!("{:.2}:{name}", number(own).or_else(|| number("vTrDur")).unwrap_or(0.6)),
                None => "0.00".into(),
            }
        };
        let (in_length, out_length) = (transition("vTrIn", "vTrDurIn"), transition("vTrOut", "vTrDurOut"));
        format!(
            "{id}\t{lane}\t{start:.3}\t{end:.3}\t{low:.3}\t{high:.3}\t{trims}\t{keys}\t{hidden}\t{locked}\t{kind}\t{volume:.0}\t{in_length}\t{out_length}\t{name}\n"
        )
    };
    project.layers.iter().rev().map(line).collect()
}

/// Why an edit was refused, for the person editing.
fn refusal(error: Error) -> String {
    match error {
        Error::Invalid(why) => why.into(),
        Error::NothingToUndo => "Nothing to undo.".into(),
        Error::NothingToRedo => "Nothing to redo.".into(),
        other => format!("Cannot edit: {other}"),
    }
}

/// `how` as in `mx_engine_trim`. Returns whether anything changed.
fn trim(open: &mut Open, id: &LayerId, how: u32, time: f64) -> Result<bool, Error> {
    let playhead = open.clock.now();
    let trim = match how {
        0 => Trim::Start(playhead),
        1 => Trim::End(playhead),
        2 => Trim::RippleStart(playhead),
        3 => Trim::RippleEnd(playhead),
        4 => Trim::DragStart(time),
        5 => Trim::DragEnd(time),
        6 => Trim::Move(time),
        7 => Trim::Roll(playhead),
        8 => Trim::Slip(time / FPS),
        9 => Trim::Slide(time / FPS),
        _ => return Err(Error::Invalid("Unknown kind of trim.")),
    };
    let Some(command) = open.session.project().trim(id, trim, &|layer| open.media.duration(layer))? else {
        return Ok(false);
    };
    open.session.execute(command)?;
    open.versions.edit();
    Ok(true)
}

/// Layer ids with line breaks between.
fn ids_of(text: &str) -> Vec<LayerId> {
    text.lines().filter(|i| !i.is_empty()).map(|i| LayerId(i.into())).collect()
}

/// `how` as in `mx_engine_timeline`. Returns whether anything changed.
fn timeline_edit(open: &mut Open, ids: String, how: u32, a: f64, b: f64) -> Result<bool, Error> {
    let first = || ids_of(&ids).into_iter().next().ok_or(Error::Invalid("Select a clip first."));
    // A transition is worked out from the clips and their files, like a trim.
    if how == 8 || how == 9 {
        let name = (a >= 0.0).then(|| mx_render::transition::IDS.get(a as usize).copied()).flatten();
        let length = b.clamp(0.1, 3.0);
        let project = open.session.project();
        let source = |layer: &LayerId| open.media.duration(layer);
        let Some(command) = project.transition(&first()?, how == 9, name, length, &source)? else {
            return Ok(false);
        };
        open.session.execute(command)?;
        open.versions.edit();
        return Ok(true);
    }
    let (mark_in, mark_out) = open.session.project().in_out();
    let edit = match how {
        0 => Edit::Marker { at: a },
        1 => Edit::InOut {
            mark_in: Some(a),
            mark_out: mark_out.filter(|o| *o > a),
        },
        2 => Edit::InOut {
            mark_in: mark_in.filter(|i| *i < a),
            mark_out: Some(a),
        },
        3 => Edit::InOut {
            mark_in: None,
            mark_out: None,
        },
        4 => Edit::MoveClips { ids: ids_of(&ids), by: a },
        5 => Edit::Keys {
            id: first()?,
            from: a,
            to: Some(b),
        },
        6 => Edit::Keys {
            id: first()?,
            from: a,
            to: None,
        },
        7 => {
            let id = first()?;
            let tree = open.session.project().state("t", &LayerId("m".into()));
            if tree.and_then(|m| m.get(&id.0)?.get("locked")?.as_bool()) == Some(true) {
                return Err(Error::Invalid("The clip is locked."));
            }
            Edit::MediaData {
                id,
                key: "vVol".into(),
                value: Some(format!("{}", a.clamp(0.0, 100.0).round())),
            }
        }
        10 => Edit::MoveToLane {
            id: first()?,
            onto: ids_of(&ids).into_iter().nth(1),
        },
        _ => return Err(Error::Invalid("Unknown timeline operation.")),
    };
    open.session.execute(Change::Edit(edit))?;
    open.versions.edit();
    Ok(true)
}

/// "in, out, markers" with tabs between; an unset point is empty, markers have commas between.
fn marks(open: &Open) -> String {
    let project = open.session.project();
    let (mark_in, mark_out) = project.in_out();
    let one = |v: Option<f64>| v.map(|v| format!("{v:.3}")).unwrap_or_default();
    let markers = project.markers().iter().map(|t| format!("{t:.3}")).collect::<Vec<_>>().join(",");
    format!("{}\t{}\t{markers}", one(mark_in), one(mark_out))
}

/// `how` as in `mx_engine_clip`. An empty `id` splits every clip under the playhead.
fn clip(open: &mut Open, id: String, how: u32) -> Result<(), Error> {
    let ids = ids_of(&id);
    let edit = match how {
        0 => Edit::Split { ids, at: open.clock.now() },
        1 | 2 => Edit::Delete { ids, ripple: how == 2 },
        3 => Edit::Duplicate { ids },
        _ => return Err(Error::Invalid("Unknown clip operation.")),
    };
    open.session.execute(Change::Edit(edit))?;
    open.versions.edit();
    Ok(())
}

/// `how` as in `mx_engine_layer`.
fn layer(open: &mut Open, id: String, how: u32, name: String) -> Result<(), Error> {
    let id = LayerId(id);
    let edit = match how {
        0 => Edit::Rename { id, name },
        1 | 2 => Edit::Hide { id, hidden: how == 1 },
        3 | 4 => Edit::Lock { id, locked: how == 3 },
        5 | 6 => Edit::Reorder { id, up: how == 5 },
        _ => return Err(Error::Invalid("Unknown layer operation.")),
    };
    open.session.execute(Change::Edit(edit))?;
    open.versions.edit();
    Ok(())
}

/// Says that an edit which changed nothing has been dealt with.
fn answer(shared: &Mutex<Shared>) {
    lock(shared).status.revision += 1;
}

/// Brings the sound, the timeline and the picture up to date after an edit.
fn edited(open: &mut Open, shared: &Mutex<Shared>) {
    open.media.adopt(open.session.project());
    let duration = open.session.project().length();
    if duration != open.duration {
        open.duration = duration;
        open.clock.control(|c| c.set_duration(duration));
        lock(shared).status.duration = duration;
    }
    open.pacer.redraw();
    let (clips, marked) = (timeline(open), marks(open));
    saving(open, shared);
    let mut new = lock(shared);
    new.clips = clips;
    new.marks = marked;
    new.status.revision += 1;
    // The mix takes a while: let the window read the new timeline meanwhile.
    drop(new);
    match mixdown(open.session.project(), &open.media, 0.0, open.duration, false) {
        Ok(mixed) => {
            open.mix = Arc::new(mixed.audio);
            open.clock.set_mix(open.mix.clone());
        }
        Err(why) => lock(shared).say(format!("Sound not updated: {why}")),
    }
}

/// Loops between the in and out points, or with neither set the whole timeline, while `on`.
fn loop_marks(open: &mut Open, on: bool) {
    let (mark_in, mark_out) = open.session.project().in_out();
    let range = on.then(|| (mark_in.unwrap_or(0.0), mark_out.unwrap_or(open.duration)));
    open.clock.control(|c| c.set_loop(range));
}

/// Straight RGBA to premultiplied BGRA.
fn for_screen(pixels: &mut [u8]) {
    for p in pixels.as_chunks_mut::<4>().0 {
        let a = u16::from(p[3]);
        let by = |c: u8| ((u16::from(c) * a + 127) / 255) as u8;
        *p = [by(p[2]), by(p[1]), by(p[0]), p[3]];
    }
}

fn frame(gpu: &Gpu, open: &mut Open, area: (u32, u32), shared: &Mutex<Shared>) -> Result<(), String> {
    let t = open.clock.now();
    let rate = match open.clock.state() {
        State::Paused => 0,
        State::Playing => 1,
        State::Shuttle(speed) => speed as i32,
    };
    let playing = rate != 0;
    {
        let mut shared = lock(shared);
        shared.status.time = t;
        shared.status.playing = u32::from(playing);
        shared.status.rate = rate;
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
    let (width, height) = fit(artboard(open.session.project()), area);
    let (picture, skipped) = gpu.draw(
        open.session.project(),
        number as f64 / FPS,
        width,
        height,
        Options::default(),
        &open.media,
    )?;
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
    let mut looping = false;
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
            let undo = matches!(next, Command::Undo);
            if let Some(open) = &mut current {
                open.stuck = false;
            }
            match next {
                Command::Quit => return,
                Command::Open(path) => {
                    let opened = open(path.clone(), shared);
                    let clips = opened.as_ref().map(timeline).unwrap_or_default();
                    let marked = opened.as_ref().map(marks).unwrap_or_default();
                    let mut status = lock(shared);
                    status.status.busy = 0;
                    match opened {
                        Ok(opened) => {
                            status.status.duration = opened.duration;
                            status.status.revision += 1;
                            status.clips = clips;
                            status.marks = marked;
                            status.status.unsaved = 0;
                            status.status.has_file = u32::from(opened.file.is_some());
                            current = Some(opened);
                        }
                        Err(why) => status.say(format!("Cannot open {}: {why}", path.display())),
                    }
                    if let Some(open) = &mut current {
                        loop_marks(open, looping);
                    }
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
                        let (paused, at_end) = (open.clock.state() == State::Paused, open.clock.now() >= open.duration - 1.0 / FPS);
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
                Command::Shuttle(way) => {
                    if let Some(open) = &mut current {
                        if way != 0 && open.media.proxies_pending() > 0 {
                            lock(shared).say(PREPARING);
                        } else {
                            open.clock.control(|c| match way {
                                0 => c.pause(),
                                w if w < 0 => c.j(),
                                _ => c.l(),
                            });
                        }
                    }
                }
                Command::Loop(on) => {
                    looping = on;
                    if let Some(open) = &mut current {
                        loop_marks(open, looping);
                    }
                }
                Command::Trim(id, how, time) => {
                    if let Some(open) = &mut current {
                        match trim(open, &LayerId(id), how, time) {
                            Ok(true) => {
                                edited(open, shared);
                                loop_marks(open, looping);
                            }
                            Ok(false) => answer(shared),
                            Err(why) => {
                                lock(shared).say(refusal(why));
                                answer(shared);
                            }
                        }
                    }
                }
                Command::Clip(id, how) => {
                    if let Some(open) = &mut current {
                        match clip(open, id, how) {
                            Ok(()) => {
                                edited(open, shared);
                                loop_marks(open, looping);
                            }
                            Err(why) => {
                                lock(shared).say(refusal(why));
                                answer(shared);
                            }
                        }
                    }
                }
                Command::Timeline(ids, how, a, b) => {
                    if let Some(open) = &mut current {
                        match timeline_edit(open, ids, how, a, b) {
                            Ok(true) => {
                                edited(open, shared);
                                loop_marks(open, looping);
                            }
                            Ok(false) => answer(shared),
                            Err(why) => {
                                lock(shared).say(refusal(why));
                                answer(shared);
                            }
                        }
                    }
                }
                Command::Layer(id, how, name) => {
                    if let Some(open) = &mut current {
                        match layer(open, id, how, name) {
                            Ok(()) => {
                                edited(open, shared);
                                loop_marks(open, looping);
                            }
                            Err(why) => {
                                lock(shared).say(refusal(why));
                                answer(shared);
                            }
                        }
                    }
                }
                Command::Undo | Command::Redo => {
                    if let Some(open) = &mut current {
                        let done = if undo { open.session.undo() } else { open.session.redo() };
                        match done {
                            Ok(()) => {
                                let at = open.versions.at;
                                open.versions.at = if undo { at - 1 } else { at + 1 };
                                edited(open, shared);
                                loop_marks(open, looping);
                            }
                            Err(why) => lock(shared).say(refusal(why)),
                        }
                    }
                }
                Command::Save(to) => {
                    let done = match &mut current {
                        Some(open) => save(open, to).inspect(|_| saving(open, shared)),
                        None => Err("nothing is open".into()),
                    };
                    let mut shared = lock(shared);
                    match done {
                        Ok(path) => shared.say(format!("Saved {}.", path.display())),
                        Err(why) => shared.say(format!("Cannot save: {why}")),
                    }
                    shared.status.saves += 1;
                }
                Command::Seek(t) => {
                    if let Some(open) = &mut current {
                        open.clock.control(|c| c.seek(t));
                    }
                }
            }
            command = inbox.try_recv().ok();
        }
        let Some(open) = current.as_mut().filter(|o| !o.stuck) else {
            continue;
        };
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
        if let Err(why) = frame(&gpu, open, area, shared) {
            lock(shared).say(why);
            // The same frame would fail again, so wait for the next command. The project stays, to be saved.
            open.stuck = true;
        }
    }
}
