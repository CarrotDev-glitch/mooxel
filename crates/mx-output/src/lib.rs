//! Sound output: the transport's samples go to the default device.
//!
//! [`Feed`] is what the device callback runs: it pulls from [`Transport`] at [`RATE`], converts to the device's
//! rate and channel count, and says which moment is being heard, which is what the picture should show.
//! [`Player`] opens the device (WASAPI). Only Windows is supported; elsewhere [`Player::open`] fails.

use mx_audio::clock::{State, Transport};
use mx_audio::{Stereo, RATE};
use std::sync::Arc;

#[cfg(windows)]
mod device;
#[cfg(windows)]
pub use device::Player;

#[cfg(not(windows))]
mod absent;
#[cfg(not(windows))]
pub use absent::Player;

pub struct Feed {
    transport: Transport,
    mix: Arc<Stereo>,
    rate: u32,
    channels: usize,
    /// The two source samples around the next output sample, and how far it is from the first. `None` until
    /// playing starts.
    between: Option<([f32; 2], [f32; 2], f64)>,
    /// Where the last buffer began, and how long after its callback it is heard. In seconds.
    buffer_start: f64,
    latency: f64,
    /// Where playing began or was moved to. Nothing earlier is heard.
    floor: f64,
    /// How far looping had jumped back by then, in seconds.
    jumped: f64,
}

impl Feed {
    /// `mix` starts at time zero. `rate` and `channels` are the device's.
    pub fn new(transport: Transport, mix: Arc<Stereo>, rate: u32, channels: u16) -> Self {
        let start = transport.unlooped();
        let jumped = start - transport.time();
        Self {
            transport,
            mix,
            rate: rate.max(1),
            channels: usize::from(channels.max(1)),
            between: None,
            buffer_start: start,
            latency: 0.0,
            floor: start,
            jumped,
        }
    }

    pub fn state(&self) -> State {
        self.transport.state()
    }

    pub fn transport(&self) -> &Transport {
        &self.transport
    }

    /// Seeks, plays, pauses, shuttles or sets the loop.
    pub fn control<R>(&mut self, f: impl FnOnce(&mut Transport) -> R) -> R {
        let now = |t: &Transport| (t.time(), t.state(), t.looped());
        let before = now(&self.transport);
        let out = f(&mut self.transport);
        if now(&self.transport) != before {
            self.between = None;
            self.floor = self.transport.unlooped();
            self.jumped = self.floor - self.transport.time();
            self.buffer_start = self.floor;
        }
        out
    }

    /// Takes effect at the current position, for a project whose sound has changed.
    pub fn set_mix(&mut self, mix: Arc<Stereo>) {
        self.mix = mix;
        self.between = None;
    }

    fn pull(&mut self) -> [f32; 2] {
        let mut sample = [0.0; 2];
        self.transport.fill(&self.mix, &mut sample);
        sample
    }

    /// Writes the next interleaved samples for the device. `latency` is how many seconds pass before the first of
    /// them is heard.
    pub fn fill(&mut self, out: &mut [f32], latency: f64) {
        out.fill(0.0);
        if self.transport.state() == State::Paused {
            self.between = None;
            return;
        }
        self.buffer_start = self.transport.unlooped();
        self.latency = latency.clamp(0.0, 2.0);
        let step = f64::from(RATE) / f64::from(self.rate);
        let (mut a, mut b, mut at) = match self.between {
            Some(v) => v,
            None => (self.pull(), self.pull(), 0.0),
        };
        for frame in out.chunks_exact_mut(self.channels) {
            while at >= 1.0 {
                (a, b) = (b, self.pull());
                at -= 1.0;
            }
            let [l, r] = [0, 1].map(|i| a[i] + (b[i] - a[i]) * at as f32);
            match frame {
                [mono] => *mono = (l + r) / 2.0,
                // Further channels of a surround device stay silent.
                [left, right, ..] => (*left, *right) = (l, r),
                [] => {}
            }
            at += step;
        }
        self.between = Some((a, b, at));
    }

    /// The moment being heard, `since` seconds after the last [`Feed::fill`]. When paused, the position.
    pub fn heard(&self, since: f64) -> f64 {
        let position = self.transport.time();
        let speed = match self.transport.state() {
            State::Paused => return position,
            State::Playing => 1.0,
            State::Shuttle(speed) => speed,
        };
        let end = self.transport.unlooped();
        let heard = (self.buffer_start + speed * (since.max(0.0) - self.latency)).clamp(self.floor.min(end), self.floor.max(end));
        // How far behind the position that is, so that what looping has added up does not show.
        let time = position + heard - end;
        let wrapped = end - position > self.jumped + 1e-9;
        match self.transport.looped() {
            // Before the loop's start: still in the time round before the last jump.
            Some((a, b)) if wrapped && time < a => (b - (a - time)).max(a),
            _ => time.max(0.0),
        }
    }
}
