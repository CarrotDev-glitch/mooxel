//! Playback for the UI shell. A thread of its own owns the GPU, the decoders and the sound device, so no call here
//! waits for any of them. The UI sends commands and picks up the newest frame.
//!
//! The C functions may be called from any thread, except that `mx_engine_free` must be the last call.

mod worker;

use std::ffi::{c_char, CStr};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;

pub(crate) enum Command {
    Open(PathBuf),
    PlayPause,
    Seek(f64),
    Shuttle(i32),
    Loop(bool),
    Area(u32, u32),
    Trim(String, u32, f64),
    Clip(String, u32),
    Layer(String, u32, String),
    Timeline(String, u32, f64, f64),
    Undo,
    Redo,
    /// To this file, or with `None` to the one the project came from.
    Save(Option<PathBuf>),
    Quit,
}

/// What the UI reads. Matches `Status` in `ui/Mooxel/Engine.cs`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct Status {
    pub time: f64,
    pub duration: f64,
    /// Goes up with every new frame.
    pub frame: u64,
    /// Goes up with every new message.
    pub message: u64,
    pub width: u32,
    pub height: u32,
    pub playing: u32,
    /// A file is being opened.
    pub busy: u32,
    /// Goes up whenever the clips change: a project opened, or an edit.
    pub revision: u64,
    /// Goes up with every save asked for, once it has succeeded or failed.
    pub saves: u64,
    /// There are edits that are not saved.
    pub unsaved: u32,
    /// The project came from a project file or has been saved to one, so it can be saved without asking where.
    pub has_file: u32,
    /// The playing speed: 1 is normal, negative is backwards, 0 is paused.
    pub rate: i32,
}

#[derive(Default)]
pub(crate) struct Shared {
    pub status: Status,
    /// The newest frame as premultiplied BGRA, which is what a WinUI bitmap holds.
    pub pixels: Vec<u8>,
    pub message: String,
    /// One line per clip, top layer first, with tabs between: id, lane from the top, start, end, how far each edge
    /// can be dragged, 1 if it can be trimmed (else 0), keyframe times with commas between, and name.
    pub clips: String,
    /// "in, out, markers" with tabs between.
    pub marks: String,
}

impl Shared {
    pub fn say(&mut self, message: impl Into<String>) {
        self.message = message.into();
        self.status.message += 1;
    }
}

pub(crate) fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    // What is shared stays usable if the other thread panicked.
    shared.lock().unwrap_or_else(|e| e.into_inner())
}

pub struct Engine {
    commands: Sender<Command>,
    shared: Arc<Mutex<Shared>>,
    thread: Option<JoinHandle<()>>,
}

impl Engine {
    fn new() -> Self {
        let (commands, inbox) = channel();
        let shared = Arc::new(Mutex::new(Shared::default()));
        let theirs = shared.clone();
        let thread = std::thread::spawn(move || {
            let after = theirs.clone();
            if std::panic::catch_unwind(move || worker::run(&inbox, &theirs)).is_err() {
                let mut shared = lock(&after);
                (shared.status.busy, shared.status.playing) = (0, 0);
                shared.say("The engine stopped after an internal error. Restart the app.");
            }
        });
        Self {
            commands,
            shared,
            thread: Some(thread),
        }
    }

    fn send(&self, command: Command) {
        // It fails only once the thread has stopped, which it has already said.
        let _ = self.commands.send(command);
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.send(Command::Quit);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[no_mangle]
pub extern "C" fn mx_engine_new() -> *mut Engine {
    Box::into_raw(Box::new(Engine::new()))
}

/// # Safety
/// `engine` must come from `mx_engine_new` and not be used again.
#[no_mangle]
pub unsafe extern "C" fn mx_engine_free(engine: *mut Engine) {
    if !engine.is_null() {
        drop(Box::from_raw(engine));
    }
}

/// Opens a project (`.json`) or a video. The answer comes through the status and the message.
///
/// # Safety
/// `engine` must come from `mx_engine_new`; `path` must be a NUL-terminated UTF-8 string or null.
#[no_mangle]
pub unsafe extern "C" fn mx_engine_open(engine: *const Engine, path: *const c_char) {
    let (Some(engine), false) = (engine.as_ref(), path.is_null()) else {
        return;
    };
    match CStr::from_ptr(path).to_str() {
        Ok(path) => {
            lock(&engine.shared).status.busy = 1;
            engine.send(Command::Open(path.into()));
        }
        Err(_) => lock(&engine.shared).say("The file name is not valid text."),
    }
}

/// # Safety
/// `engine` must come from `mx_engine_new`.
#[no_mangle]
pub unsafe extern "C" fn mx_engine_play_pause(engine: *const Engine) {
    if let Some(engine) = engine.as_ref() {
        engine.send(Command::PlayPause);
    }
}

/// # Safety
/// `engine` must come from `mx_engine_new`.
#[no_mangle]
pub unsafe extern "C" fn mx_engine_seek(engine: *const Engine, time: f64) {
    if let Some(engine) = engine.as_ref() {
        if time.is_finite() {
            engine.send(Command::Seek(time));
        }
    }
}

/// J, K and L: a negative `way` plays backwards, a positive one forwards, each faster when repeated, up to eight
/// times. Zero stops.
///
/// # Safety
/// `engine` must come from `mx_engine_new`.
#[no_mangle]
pub unsafe extern "C" fn mx_engine_shuttle(engine: *const Engine, way: i32) {
    if let Some(engine) = engine.as_ref() {
        engine.send(Command::Shuttle(way));
    }
}

/// With a nonzero `on`, normal playing goes round between the in and out points.
///
/// # Safety
/// `engine` must come from `mx_engine_new`.
#[no_mangle]
pub unsafe extern "C" fn mx_engine_loop(engine: *const Engine, on: u32) {
    if let Some(engine) = engine.as_ref() {
        engine.send(Command::Loop(on != 0));
    }
}

/// Trims the clip of layer `id`. `how`: 0 start to the playhead, 1 end to the playhead, 2 and 3 the same but
/// closing the gap (video only), 4 start to `time`, 5 end to `time` (a dragged edge), 6 move to start at `time`,
/// 7 roll the cut to the playhead, 8 slip and 9 slide by `time` frames (negative is earlier). Times are in
/// seconds; 0 to 3 and 7 take none.
///
/// # Safety
/// `engine` must come from `mx_engine_new`; `id` must be a NUL-terminated UTF-8 string or null.
#[no_mangle]
pub unsafe extern "C" fn mx_engine_trim(engine: *const Engine, id: *const c_char, how: u32, time: f64) {
    let (Some(engine), false) = (engine.as_ref(), id.is_null()) else {
        return;
    };
    if let (Ok(id), true) = (CStr::from_ptr(id).to_str(), time.is_finite()) {
        engine.send(Command::Trim(id.into(), how, time));
    }
}

/// Works on the clip of layer `id`. `how`: 0 split at the playhead, 1 delete, 2 delete and close the gap,
/// 3 duplicate. With an empty `id`, 0 splits every clip under the playhead.
///
/// # Safety
/// `engine` must come from `mx_engine_new`; `id` must be a NUL-terminated UTF-8 string or null.
#[no_mangle]
pub unsafe extern "C" fn mx_engine_clip(engine: *const Engine, id: *const c_char, how: u32) {
    let (Some(engine), false) = (engine.as_ref(), id.is_null()) else {
        return;
    };
    if let Ok(id) = CStr::from_ptr(id).to_str() {
        engine.send(Command::Clip(id.into(), how));
    }
}

/// Changes the track of a layer. `how`: 0 rename to `name`, 1 hide, 2 show, 3 lock, 4 unlock, 5 up, 6 down.
///
/// # Safety
/// `engine` must come from `mx_engine_new`; `id` and `name` must be NUL-terminated UTF-8 strings or null.
#[no_mangle]
pub unsafe extern "C" fn mx_engine_layer(engine: *const Engine, id: *const c_char, how: u32, name: *const c_char) {
    let (Some(engine), false, false) = (engine.as_ref(), id.is_null(), name.is_null()) else {
        return;
    };
    if let (Ok(id), Ok(name)) = (CStr::from_ptr(id).to_str(), CStr::from_ptr(name).to_str()) {
        engine.send(Command::Layer(id.into(), how, name.into()));
    }
}

/// `how`: 0 toggle a marker at `a`, 1 in point at `a`, 2 out point at `a`, 3 clear both, 4 move clips by `a`,
/// 5 move keyframes from `a` to `b`, 6 delete keyframes at `a`, 7 volume `a` percent, 8 and 9 the transition at the cut at
/// the start or end: number `a` in the list (negative removes it), `b` seconds long, 10 move the first
/// id to the track of the second, or to a track of its own without one.
/// `ids` are layer ids with line breaks between.
///
/// # Safety
/// `engine` must come from `mx_engine_new`; `ids` must be a NUL-terminated UTF-8 string or null.
#[no_mangle]
pub unsafe extern "C" fn mx_engine_timeline(engine: *const Engine, ids: *const c_char, how: u32, a: f64, b: f64) {
    let (Some(engine), false) = (engine.as_ref(), ids.is_null()) else {
        return;
    };
    if let (Ok(ids), true) = (CStr::from_ptr(ids).to_str(), a.is_finite() && b.is_finite()) {
        engine.send(Command::Timeline(ids.into(), how, a, b));
    }
}

/// # Safety
/// `engine` must come from `mx_engine_new`.
#[no_mangle]
pub unsafe extern "C" fn mx_engine_undo(engine: *const Engine) {
    if let Some(engine) = engine.as_ref() {
        engine.send(Command::Undo);
    }
}

/// # Safety
/// `engine` must come from `mx_engine_new`.
#[no_mangle]
pub unsafe extern "C" fn mx_engine_redo(engine: *const Engine) {
    if let Some(engine) = engine.as_ref() {
        engine.send(Command::Redo);
    }
}

/// Saves the project as a project file. With a null `path`, to the file it came from. `saves` goes up when this is
/// done, `unsaved` is 0 if it worked, and the message says what happened.
///
/// # Safety
/// `engine` must come from `mx_engine_new`; `path` must be a NUL-terminated UTF-8 string or null.
#[no_mangle]
pub unsafe extern "C" fn mx_engine_save(engine: *const Engine, path: *const c_char) {
    let Some(engine) = engine.as_ref() else {
        return;
    };
    if path.is_null() {
        return engine.send(Command::Save(None));
    }
    match CStr::from_ptr(path).to_str() {
        Ok(path) => engine.send(Command::Save(Some(path.into()))),
        Err(_) => {
            let mut shared = lock(&engine.shared);
            shared.status.saves += 1;
            shared.say("The file name is not valid text.");
        }
    }
}

/// The room the preview has, in screen pixels. Frames are drawn to fit it.
///
/// # Safety
/// `engine` must come from `mx_engine_new`.
#[no_mangle]
pub unsafe extern "C" fn mx_engine_area(engine: *const Engine, width: u32, height: u32) {
    if let Some(engine) = engine.as_ref() {
        engine.send(Command::Area(width, height));
    }
}

/// # Safety
/// `engine` must come from `mx_engine_new`; `status` must point to a `Status`.
#[no_mangle]
pub unsafe extern "C" fn mx_engine_status(engine: *const Engine, status: *mut Status) {
    if let (Some(engine), false) = (engine.as_ref(), status.is_null()) {
        status.write(lock(&engine.shared).status);
    }
}

/// Copies the newest frame into `pixels` if it is `width` x `height` x 4 bytes long, as `length` says. Returns 1
/// if it did, else 0: read the status again for the size.
///
/// # Safety
/// `engine` must come from `mx_engine_new`; `pixels` must have room for `length` bytes.
#[no_mangle]
pub unsafe extern "C" fn mx_engine_frame(engine: *const Engine, pixels: *mut u8, length: usize) -> i32 {
    let (Some(engine), false) = (engine.as_ref(), pixels.is_null()) else {
        return 0;
    };
    let shared = lock(&engine.shared);
    if shared.pixels.is_empty() || shared.pixels.len() != length {
        return 0;
    }
    std::ptr::copy_nonoverlapping(shared.pixels.as_ptr(), pixels, length);
    1
}

/// Copies the newest message, cut to fit, as UTF-8 without a closing NUL. Returns the number of bytes.
///
/// # Safety
/// `engine` must come from `mx_engine_new`; `text` must have room for `length` bytes.
#[no_mangle]
pub unsafe extern "C" fn mx_engine_message(engine: *const Engine, text: *mut u8, length: usize) -> usize {
    let (Some(engine), false) = (engine.as_ref(), text.is_null()) else {
        return 0;
    };
    let shared = lock(&engine.shared);
    let mut end = shared.message.len().min(length);
    while !shared.message.is_char_boundary(end) {
        end -= 1;
    }
    std::ptr::copy_nonoverlapping(shared.message.as_ptr(), text, end);
    end
}

/// Copies the clips as UTF-8 if all of them fit in `length` bytes. Returns the number of bytes they take.
///
/// # Safety
/// `engine` must come from `mx_engine_new`; `text` must have room for `length` bytes, or be null.
#[no_mangle]
pub unsafe extern "C" fn mx_engine_clips(engine: *const Engine, text: *mut u8, length: usize) -> usize {
    let Some(engine) = engine.as_ref() else {
        return 0;
    };
    let shared = lock(&engine.shared);
    if !text.is_null() && shared.clips.len() <= length {
        std::ptr::copy_nonoverlapping(shared.clips.as_ptr(), text, shared.clips.len());
    }
    shared.clips.len()
}

/// The in point, out point and markers, copied like `mx_engine_clips`.
///
/// # Safety
/// `engine` must come from `mx_engine_new`; `text` must have room for `length` bytes, or be null.
#[no_mangle]
pub unsafe extern "C" fn mx_engine_marks(engine: *const Engine, text: *mut u8, length: usize) -> usize {
    let Some(engine) = engine.as_ref() else {
        return 0;
    };
    let shared = lock(&engine.shared);
    if !text.is_null() && shared.marks.len() <= length {
        std::ptr::copy_nonoverlapping(shared.marks.as_ptr(), text, shared.marks.len());
    }
    shared.marks.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CString;
    use std::time::{Duration, Instant};

    fn wait(engine: *const Engine, what: &str, done: impl Fn(Status) -> bool) -> Status {
        let start = Instant::now();
        loop {
            let mut status = Status::default();
            unsafe { mx_engine_status(engine, &mut status) };
            if done(status) {
                return status;
            }
            let mut text = [0; 500];
            let n = unsafe { mx_engine_message(engine, text.as_mut_ptr(), text.len()) };
            assert!(
                start.elapsed() < Duration::from_secs(60),
                "{what}: {status:?} {}",
                String::from_utf8_lossy(&text[..n])
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// The tests take turns: each makes a GPU device, and two at once are a suspect for the access violation
    /// seen on Windows CI.
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

    fn clips(engine: *const Engine) -> String {
        let mut text = [0; 1000];
        let n = unsafe { mx_engine_clips(engine, text.as_mut_ptr(), text.len()) };
        String::from_utf8_lossy(&text[..n]).into_owned()
    }

    fn lock_turn() -> MutexGuard<'static, ()> {
        // A test that failed must not fail the next.
        ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn message(engine: *const Engine) -> String {
        let mut text = [0; 500];
        let n = unsafe { mx_engine_message(engine, text.as_mut_ptr(), text.len()) };
        String::from_utf8_lossy(&text[..n]).into_owned()
    }

    #[test]
    fn a_large_video_plays_only_once_its_proxy_is_ready() {
        let _turn = lock_turn();
        let tools = match mx_media::Tools::find() {
            Ok(tools) => tools,
            Err(e) => {
                assert!(std::env::var_os("MOOXEL_REQUIRE_FFMPEG").is_none(), "{e}");
                return eprintln!("SKIPPED: {e}");
            }
        };
        let folder = std::env::temp_dir().join(format!("mx-engine-proxy-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        // Only this test makes proxies, so no other reads the variable.
        std::env::set_var("MOOXEL_CACHE", &folder);
        let video = folder.join("large.mp4");
        let made = std::process::Command::new(&tools.ffmpeg)
            .args(["-v", "error", "-f", "lavfi", "-i", "testsrc2=size=1080x1920:rate=30:duration=60"])
            .args(["-pix_fmt", "yuv420p"])
            .arg(&video)
            .status()
            .unwrap();
        assert!(made.success());
        let engine = mx_engine_new();
        let name = CString::new(video.to_str().unwrap()).unwrap();
        unsafe {
            mx_engine_open(engine, name.as_ptr());
        }
        let opened = wait(engine, "opened", |s| s.busy == 0 && s.frame > 0);
        assert_eq!((opened.playing, opened.has_file), (0, 0));
        assert!(message(engine).starts_with("Preparing"), "{}", message(engine));
        assert_eq!(
            clips(engine),
            "v0\t0\t0.000\t60.000\t0.000\t60.000\t1\t\t0\t0\tv\t100\t0.00\t0.00\tv0\n"
        );
        // Ask only after the open state has made the proxy wait explicit.
        unsafe { mx_engine_play_pause(engine) };
        let blocked = wait(engine, "blocked", |s| s.playing == 0);
        assert_eq!(blocked.playing, 0);
        wait(engine, "proxy", |_| message(engine) == "Preview ready.");
        unsafe { mx_engine_play_pause(engine) };
        wait(engine, "playing", |s| s.playing == 1 && s.time > 0.2);
        unsafe { mx_engine_play_pause(engine) };
        unsafe { mx_engine_seek(engine, 1.0) };
        let before = wait(engine, "seek", |s| s.playing == 0 && (s.time - 1.0).abs() < 0.04);
        let v0 = CString::new("v0").unwrap();
        // `[` at the playhead, then a dragged right edge.
        unsafe { mx_engine_trim(engine, v0.as_ptr(), 0, 0.0) };
        wait(engine, "trim", |s| s.revision == before.revision + 1 && s.frame > before.frame);
        assert_eq!(
            clips(engine),
            "v0\t0\t1.000\t60.000\t0.000\t60.000\t1\t\t0\t0\tv\t100\t0.00\t0.00\tv0\n"
        );
        unsafe { mx_engine_trim(engine, v0.as_ptr(), 5, 59.0) };
        wait(engine, "drag", |s| s.revision == before.revision + 2);
        assert_eq!(
            clips(engine),
            "v0\t0\t1.000\t59.000\t0.000\t60.000\t1\t\t0\t0\tv\t100\t0.00\t0.00\tv0\n"
        );
        unsafe { mx_engine_undo(engine) };
        unsafe { mx_engine_undo(engine) };
        wait(engine, "undo", |s| s.revision == before.revision + 4);
        assert_eq!(
            clips(engine),
            "v0\t0\t0.000\t60.000\t0.000\t60.000\t1\t\t0\t0\tv\t100\t0.00\t0.00\tv0\n"
        );
        unsafe { mx_engine_redo(engine) };
        wait(engine, "redo", |s| s.revision == before.revision + 5);
        assert_eq!(
            clips(engine),
            "v0\t0\t1.000\t60.000\t0.000\t60.000\t1\t\t0\t0\tv\t100\t0.00\t0.00\tv0\n"
        );
        // What cannot be done is said, and changes nothing.
        unsafe { mx_engine_redo(engine) };
        unsafe { mx_engine_redo(engine) };
        wait(engine, "nothing", |_| message(engine) == "Nothing to redo.");
        // A video becomes a project file that holds it, and opens with the trim.
        let project = folder.join("made.json");
        let name = CString::new(project.to_str().unwrap()).unwrap();
        unsafe { mx_engine_save(engine, name.as_ptr()) };
        let saved = wait(engine, "save", |s| s.saves == 1 && s.unsaved == 0 && s.has_file == 1);
        unsafe { mx_engine_open(engine, name.as_ptr()) };
        wait(engine, "reopened", |s| s.busy == 0 && s.revision == saved.revision + 1);
        assert_eq!(
            clips(engine),
            "v0\t0\t1.000\t59.000\t0.000\t60.000\t1\t\t0\t0\tv\t100\t0.00\t0.00\tv0\n"
        );
        unsafe { mx_engine_free(engine) };
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn edits_are_saved_and_the_file_as_opened_is_kept() {
        let _turn = lock_turn();
        if let Err(e) = mx_media::Tools::find() {
            assert!(std::env::var_os("MOOXEL_REQUIRE_FFMPEG").is_none(), "{e}");
            return eprintln!("SKIPPED: {e}");
        }
        let folder = std::env::temp_dir().join(format!("mx-engine-save-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (path, other) = (folder.join("one clip.json"), folder.join("other.json"));
        let original = r##"{"schema":"mooxel.project","version":1,"assets":[],"doc":{"v":1,"duration":10,
            "ratio":"16:9","bg":{"mode":"solid","color":"#000000"},"layers":[{"id":"a","type":"image","css":""}],
            "state":{"c":[{"id":"row-bg","left":"0px","width":"1000px"},{"id":"row-a","left":"0px","width":"1000px"}]},
            "p1":{}}}"##;
        std::fs::write(&path, original).unwrap();
        let name = |p: &std::path::Path| CString::new(p.to_str().unwrap()).unwrap();
        let engine = mx_engine_new();
        let a = CString::new("a").unwrap();
        unsafe { mx_engine_open(engine, name(&path).as_ptr()) };
        let opened = wait(engine, "opened", |s| s.busy == 0 && s.revision == 1);
        assert_eq!((opened.unsaved, opened.has_file), (0, 1));
        unsafe { mx_engine_trim(engine, a.as_ptr(), 5, 4.0) };
        wait(engine, "trim", |s| s.revision == 2 && s.unsaved == 1);
        // Undone back to what is in the file, there is nothing to save.
        unsafe { mx_engine_undo(engine) };
        wait(engine, "undo", |s| s.revision == 3 && s.unsaved == 0);
        unsafe { mx_engine_redo(engine) };
        wait(engine, "redo", |s| s.revision == 4 && s.unsaved == 1);

        unsafe { mx_engine_save(engine, std::ptr::null()) };
        wait(engine, "save", |s| s.saves == 1 && s.unsaved == 0);
        assert_eq!(std::fs::read_to_string(folder.join("one clip.json.bak")).unwrap(), original);
        assert!(std::fs::read_to_string(&path).unwrap().contains("400px"));

        // A second save keeps the copy of the file as it was opened.
        unsafe { mx_engine_trim(engine, a.as_ptr(), 5, 3.0) };
        unsafe { mx_engine_save(engine, std::ptr::null()) };
        wait(engine, "second save", |s| s.saves == 2 && s.unsaved == 0);
        assert_eq!(std::fs::read_to_string(folder.join("one clip.json.bak")).unwrap(), original);

        // A save that fails says so and leaves the edits unsaved.
        unsafe { mx_engine_trim(engine, a.as_ptr(), 5, 2.0) };
        let nowhere = folder.join("no such folder").join("x.json");
        unsafe { mx_engine_save(engine, name(&nowhere).as_ptr()) };
        wait(engine, "failed save", |s| s.saves == 3);
        assert_eq!(wait(engine, "still unsaved", |_| true).unsaved, 1);
        assert!(message(engine).starts_with("Cannot save"), "{}", message(engine));
        // Nothing but a project file is written over.
        unsafe { mx_engine_save(engine, name(&folder.join("video.mp4")).as_ptr()) };
        wait(engine, "not a project", |s| s.saves == 4);
        assert!(!folder.join("video.mp4").exists());

        // Save as, then open what was saved.
        unsafe { mx_engine_save(engine, name(&other).as_ptr()) };
        wait(engine, "save as", |s| s.saves == 5 && s.unsaved == 0);
        let before = clips(engine);
        unsafe { mx_engine_open(engine, name(&other).as_ptr()) };
        wait(engine, "reopened", |s| s.busy == 0 && s.revision == 7);
        assert_eq!(clips(engine), before);
        assert_eq!(before, "a\t0\t0.000\t2.000\t0.000\t10.000\t1\t\t0\t0\t-\t100\t0.00\t0.00\ta\n");

        // A duplicate shares the track; splitting and deleting the copy with its gap leave the first clip.
        unsafe { mx_engine_clip(engine, a.as_ptr(), 3) };
        wait(engine, "duplicate", |s| s.revision == 8);
        assert!(clips(engine).contains("el-new-1\t0\t2.000\t4.000"), "{}", clips(engine));
        unsafe { mx_engine_seek(engine, 3.0) };
        wait(engine, "seek", |s| s.time == 3.0);
        unsafe { mx_engine_clip(engine, c"".as_ptr(), 0) };
        wait(engine, "split", |s| s.revision == 9);
        unsafe { mx_engine_clip(engine, c"el-new-1".as_ptr(), 2) };
        wait(engine, "delete", |s| s.revision == 10);
        assert!(clips(engine).contains("el-new-2\t0\t2.000\t3.000"), "{}", clips(engine));
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 3, "no temporary file is left");
        unsafe { mx_engine_free(engine) };
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Skipped where FFmpeg is missing, unless `MOOXEL_REQUIRE_FFMPEG` is set.
    #[test]
    fn opens_a_project_draws_plays_and_pauses() {
        let _turn = lock_turn();
        if let Err(e) = mx_media::Tools::find() {
            assert!(std::env::var_os("MOOXEL_REQUIRE_FFMPEG").is_none(), "{e}");
            return eprintln!("SKIPPED: {e}");
        }
        let path = std::env::temp_dir().join(format!("mx-engine-{}.json", std::process::id()));
        // A red canvas, so that the byte order shows.
        std::fs::write(
            &path,
            r##"{"schema":"mooxel.project","version":1,"assets":[],"doc":{"v":1,"layers":[],"duration":30,
            "ratio":"16:9","bg":{"mode":"solid","color":"#FF0000"},"state":{},"p1":{}}}"##,
        )
        .unwrap();
        let engine = mx_engine_new();
        let name = CString::new(path.to_str().unwrap()).unwrap();
        unsafe {
            mx_engine_area(engine, 320, 320);
            mx_engine_open(engine, name.as_ptr());
        }
        let first = wait(engine, "first frame", |s| s.frame > 0 && s.busy == 0);
        assert_eq!((first.width, first.height, first.duration), (320, 180, 30.0));
        let mut pixels = vec![0; 320 * 180 * 4];
        assert_eq!(unsafe { mx_engine_frame(engine, pixels.as_mut_ptr(), pixels.len()) }, 1);
        assert_eq!(pixels[..4], [0, 0, 255, 255]);
        assert_eq!(unsafe { mx_engine_frame(engine, pixels.as_mut_ptr(), 4) }, 0);

        unsafe { mx_engine_play_pause(engine) };
        wait(engine, "playing", |s| s.playing == 1 && s.time > 0.2);
        unsafe { mx_engine_play_pause(engine) };
        wait(engine, "paused", |s| s.playing == 0);
        unsafe { mx_engine_seek(engine, 10.0) };
        wait(engine, "seek", |s| (s.time - 10.0).abs() < 0.04);

        // A file that cannot be opened says so and leaves the project in place.
        let missing = CString::new("no such file.json").unwrap();
        unsafe { mx_engine_open(engine, missing.as_ptr()) };
        let after = wait(engine, "failure", |s| s.busy == 0 && s.message > first.message);
        assert_eq!(after.duration, 30.0);
        unsafe { mx_engine_free(engine) };
        std::fs::remove_file(path).unwrap();
    }
}
