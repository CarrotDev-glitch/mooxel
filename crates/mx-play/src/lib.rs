//! The playback loop's decisions, kept apart from the window: which clock to follow and which frame is due.

use mx_audio::clock::{State, Transport};
use mx_audio::{Stereo, RATE};
use mx_media::{probe, Tools};
use mx_model::Project;
use mx_output::Player;
use mx_render::scene::artboard;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

/// The time the picture follows: the sound device where there is one, else the computer's clock.
pub enum Clock {
    Device(Player),
    Silent { transport: Transport, at: Instant, owed: f64 },
}

impl Clock {
    /// Opens the sound device. Without one, returns the silent clock and the reason.
    pub fn open(transport: Transport, mix: Arc<Stereo>) -> (Self, Option<String>) {
        match Player::open(transport.clone(), mix) {
            Ok(player) => (Self::Device(player), None),
            Err(why) => (Self::silent(transport), Some(why)),
        }
    }

    pub fn silent(transport: Transport) -> Self {
        Self::Silent {
            transport,
            at: Instant::now(),
            owed: 0.0,
        }
    }

    pub fn control<R>(&mut self, f: impl FnOnce(&mut Transport) -> R) -> R {
        match self {
            Self::Device(player) => player.control(f),
            Self::Silent { transport, at, owed } => {
                (*at, *owed) = (Instant::now(), 0.0);
                f(transport)
            }
        }
    }

    /// Plays `mix` from here on, after an edit.
    pub fn set_mix(&self, mix: Arc<Stereo>) {
        if let Self::Device(player) = self {
            player.set_mix(mix);
        }
    }

    pub fn state(&self) -> State {
        match self {
            Self::Device(player) => player.state(),
            Self::Silent { transport, .. } => transport.state(),
        }
    }

    /// The moment to show now. `elapsed` is the wall time since the last call, for shuttling.
    pub fn now(&mut self, elapsed: f64) -> f64 {
        match self {
            Self::Device(player) => {
                player.tick(elapsed);
                player.time()
            }
            Self::Silent { transport, at, owed } => {
                let passed = at.elapsed().as_secs_f64();
                *at = Instant::now();
                match transport.state() {
                    State::Playing => {
                        *owed += passed * f64::from(RATE);
                        let samples = owed.floor();
                        *owed -= samples;
                        let mut unused = vec![0.0; samples as usize * 2];
                        transport.fill(&Stereo::silent(0), &mut unused);
                    }
                    _ => transport.tick(elapsed),
                }
                transport.time()
            }
        }
    }

    /// Whether there is now a better device to play on: the default changed, or one appeared where there was none.
    /// Asks the system, so not for every frame.
    pub fn moved(&self) -> bool {
        match self {
            Self::Device(player) => player.moved(),
            Self::Silent { .. } => Player::available(),
        }
    }

    /// Where playing is and what it is doing, to open another clock with.
    pub fn transport(&self) -> Transport {
        match self {
            Self::Device(player) => player.transport(),
            Self::Silent { transport, .. } => transport.clone(),
        }
    }

    /// The name of the sound device played on.
    pub fn device(&self) -> Option<&str> {
        match self {
            Self::Device(player) => player.name(),
            Self::Silent { .. } => None,
        }
    }

    /// Why the sound device stopped, if it did.
    pub fn error(&self) -> Option<String> {
        match self {
            Self::Device(player) => player.error(),
            Self::Silent { .. } => None,
        }
    }
}

/// Which frames get drawn, and how many were passed over.
#[derive(Debug, Default)]
pub struct Pacer {
    last: Option<i64>,
    pub shown: u64,
    pub dropped: u64,
    /// Frames first shown with an older picture in them, because decoding was behind.
    pub late: u64,
    /// The frame on screen is to be drawn again.
    again: bool,
    /// The frame on screen has been counted in `late`.
    counted: bool,
}

impl Pacer {
    /// The number of the frame due at `t`, or `None` if it is already on screen. While `playing`, frames jumped
    /// over count as dropped.
    pub fn due(&mut self, t: f64, fps: f64, playing: bool) -> Option<i64> {
        let frame = (t * fps + 1e-6).floor() as i64;
        if self.last == Some(frame) {
            return std::mem::take(&mut self.again).then_some(frame);
        }
        (self.again, self.counted) = (false, false);
        if playing {
            if let Some(last) = self.last {
                self.dropped += u64::try_from(frame - last - 1).unwrap_or(0);
            }
            self.shown += 1;
        }
        self.last = Some(frame);
        Some(frame)
    }

    /// The frame just drawn had an old picture in it: hand it out again, without counting it as a new one.
    pub fn stale(&mut self, playing: bool) {
        self.again = true;
        if playing && !self.counted {
            self.late += 1;
            self.counted = true;
        }
    }

    /// Draw the next frame asked for even if its number is unchanged.
    pub fn redraw(&mut self) {
        self.last = None;
    }
}

/// The largest picture of shape `board` that fits in `window`.
pub fn fit(board: [f64; 2], window: (u32, u32)) -> (u32, u32) {
    let scale = (f64::from(window.0) / board[0]).min(f64::from(window.1) / board[1]);
    let side = |v: f64, max: u32| ((v * scale).round() as u32).clamp(1, max.max(1));
    (side(board[0], window.0), side(board[1], window.1))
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
pub fn load(tools: &Tools, paths: &[PathBuf], layers: usize) -> Result<Project, String> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_are_drawn_once_and_jumps_are_counted() {
        let mut p = Pacer::default();
        assert_eq!(p.due(0.0, 30.0, true), Some(0));
        assert_eq!(p.due(0.02, 30.0, true), None);
        assert_eq!(p.due(1.0 / 30.0, 30.0, true), Some(1));
        assert_eq!(p.due(5.0 / 30.0, 30.0, true), Some(5));
        assert_eq!((p.shown, p.dropped), (3, 3));
        // Scrubbing is not dropping.
        assert_eq!(p.due(2.0, 30.0, false), Some(60));
        assert_eq!((p.shown, p.dropped), (3, 3));
    }

    #[test]
    fn a_stale_frame_is_drawn_again_and_counted_once() {
        let mut p = Pacer::default();
        assert_eq!(p.due(0.0, 30.0, true), Some(0));
        p.stale(true);
        assert_eq!(p.due(0.01, 30.0, true), Some(0));
        p.stale(true);
        assert_eq!(p.due(0.02, 30.0, true), Some(0));
        assert_eq!(p.due(0.02, 30.0, true), None);
        assert_eq!((p.shown, p.dropped, p.late), (1, 0, 1));
    }

    #[test]
    fn the_picture_keeps_its_shape() {
        assert_eq!(fit([1920.0, 1080.0], (960, 960)), (960, 540));
        assert_eq!(fit([1080.0, 1920.0], (960, 960)), (540, 960));
    }

    #[test]
    fn the_silent_clock_plays_and_stops_at_the_end() {
        let mut clock = Clock::silent(Transport::new(0.05, 30.0));
        clock.control(Transport::play);
        std::thread::sleep(std::time::Duration::from_millis(80));
        assert!((clock.now(0.08) - 0.05).abs() < 1e-9);
        assert_eq!(clock.state(), State::Paused);
    }
}
