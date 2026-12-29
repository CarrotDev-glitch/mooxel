//! The playback clock and J/K/L shuttle.
//!
//! While audio plays, time is the count of samples handed to the device, so picture follows sound. A device
//! callback calls [`Transport::fill`]; the UI reads [`Transport::time`]. Other shuttle speeds are silent and
//! advance on [`Transport::tick`], as in the editor.

use crate::{Stereo, RATE};

const SPEEDS: [f64; 4] = [1.0, 2.0, 4.0, 8.0];

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum State {
    Paused,
    /// Forwards at normal speed, with sound.
    Playing,
    /// Silent, at this many seconds a second. Negative is backwards.
    Shuttle(f64),
}

#[derive(Debug, Clone)]
pub struct Transport {
    /// Position in samples. A whole number while playing, so it does not drift.
    position: f64,
    length: f64,
    frame: f64,
    direction: i8,
    speed: usize,
    k_held: bool,
}

impl Transport {
    pub fn new(duration: f64, fps: f64) -> Self {
        Self {
            position: 0.0,
            length: (duration.max(0.0) * f64::from(RATE)).round(),
            frame: f64::from(RATE) / if fps > 0.0 { fps } else { 30.0 },
            direction: 0,
            speed: 0,
            k_held: false,
        }
    }

    pub fn time(&self) -> f64 {
        self.position / f64::from(RATE)
    }

    pub fn state(&self) -> State {
        match self.direction {
            0 => State::Paused,
            1 if self.speed == 0 => State::Playing,
            d => State::Shuttle(f64::from(d) * SPEEDS[self.speed]),
        }
    }

    /// The project's length changed.
    pub fn set_duration(&mut self, seconds: f64) {
        self.length = (seconds.max(0.0) * f64::from(RATE)).round();
        self.position = self.position.min(self.length);
    }

    pub fn seek(&mut self, seconds: f64) {
        self.position = (seconds * f64::from(RATE)).round().clamp(0.0, self.length);
    }

    pub fn play(&mut self) {
        if self.position >= self.length {
            self.position = 0.0;
        }
        (self.direction, self.speed) = (1, 0);
    }

    pub fn pause(&mut self) {
        (self.direction, self.speed) = (0, 0);
    }

    /// K down stops. While it is held, J and L step one frame.
    pub fn k(&mut self, down: bool) {
        self.k_held = down;
        if down {
            self.pause();
        }
    }

    pub fn j(&mut self) {
        self.shuttle(-1);
    }

    pub fn l(&mut self) {
        self.shuttle(1);
    }

    fn shuttle(&mut self, d: i8) {
        if self.k_held {
            self.position = (self.position + f64::from(d) * self.frame).clamp(0.0, self.length);
        } else if self.direction == d {
            self.speed = (self.speed + 1).min(SPEEDS.len() - 1);
        } else {
            (self.direction, self.speed) = (d, 0);
        }
    }

    /// Advances a silent shuttle by `elapsed` seconds of wall time.
    pub fn tick(&mut self, elapsed: f64) {
        let State::Shuttle(rate) = self.state() else { return };
        self.position += rate * elapsed.clamp(0.0, 0.1) * f64::from(RATE);
        if self.position <= 0.0 || self.position >= self.length {
            self.position = self.position.clamp(0.0, self.length);
            self.pause();
        }
    }

    /// Writes the next interleaved stereo samples of `mix`, which starts at time zero. Silence unless playing.
    pub fn fill(&mut self, mix: &Stereo, out: &mut [f32]) {
        out.fill(0.0);
        if self.state() != State::Playing {
            return;
        }
        let (pairs, _) = out.as_chunks_mut::<2>();
        for pair in pairs {
            if self.position >= self.length {
                self.pause();
                break;
            }
            let i = self.position as usize;
            if i < mix.len() {
                pair[0] = mix.left[i];
                pair[1] = mix.right[i];
            }
            self.position += 1.0;
        }
    }
}
