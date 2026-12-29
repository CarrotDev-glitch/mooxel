//! The playback clock and J/K/L shuttle.
//!
//! While audio plays, time is the count of samples handed to the device, so picture follows sound. A device
//! callback calls [`Transport::fill`]; the UI reads [`Transport::time`]. Shuttling is heard too: faster and
//! backwards play the same samples at that rate, so the pitch changes with the speed.

use crate::{Stereo, RATE};

const SPEEDS: [f64; 4] = [1.0, 2.0, 4.0, 8.0];

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum State {
    Paused,
    /// Forwards at normal speed, with sound.
    Playing,
    /// At this many seconds a second. Negative is backwards.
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
    /// The samples played over and over at normal speed, if looping.
    looped: Option<(f64, f64)>,
    /// How far looping has jumped back, in samples, in all.
    jumped: f64,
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
            looped: None,
            jumped: 0.0,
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

    /// The position as if looping had never jumped back, to measure how far playing has gone.
    pub fn unlooped(&self) -> f64 {
        (self.position + self.jumped) / f64::from(RATE)
    }

    /// The part looped, in seconds.
    pub fn looped(&self) -> Option<(f64, f64)> {
        let rate = f64::from(RATE);
        self.looped.map(|(a, b)| (a / rate, b.min(self.length) / rate))
    }

    /// Loops this part while playing at normal speed, or nothing with `None`.
    pub fn set_loop(&mut self, seconds: Option<(f64, f64)>) {
        let at = |t: f64| (t.max(0.0) * f64::from(RATE)).round();
        self.looped = seconds.map(|(a, b)| (at(a), at(b))).filter(|(a, b)| a < b);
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
        (self.direction, self.speed) = (1, 0);
        self.rewind();
    }

    /// Before playing forwards: from the end, start again.
    fn rewind(&mut self) {
        match self.looped {
            Some((a, b)) if a < self.length && self.position >= b.min(self.length) => self.position = a,
            _ if self.position >= self.length => self.position = 0.0,
            _ => {}
        }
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
            let stopped = self.direction == 0;
            (self.direction, self.speed) = (d, 0);
            if stopped && d > 0 {
                self.rewind();
            }
        }
    }

    /// Writes the next interleaved stereo samples of `mix`, which starts at time zero, and moves on by them.
    /// Silence when paused.
    pub fn fill(&mut self, mix: &Stereo, out: &mut [f32]) {
        out.fill(0.0);
        let (pairs, _) = out.as_chunks_mut::<2>();
        for pair in pairs {
            let speed = SPEEDS[self.speed];
            match self.direction {
                0 => break,
                1 => {
                    if let (0, Some((a, b))) = (self.speed, self.looped) {
                        let b = b.min(self.length);
                        if a < b && self.position >= b {
                            self.jumped += self.position - a;
                            self.position = a;
                        }
                    }
                    if self.position >= self.length {
                        self.pause();
                        break;
                    }
                    *pair = average(mix, self.position, speed);
                    self.position = (self.position + speed).min(self.length);
                }
                _ => {
                    if self.position <= 0.0 {
                        self.pause();
                        break;
                    }
                    let from = (self.position - speed).max(0.0);
                    *pair = average(mix, from, self.position - from);
                    self.position = from;
                }
            }
        }
    }
}

/// The mean of the `count` samples from `from`: skipping them instead would add noise that is not in the sound.
fn average(mix: &Stereo, from: f64, count: f64) -> [f32; 2] {
    let first = from as usize;
    let count = (count as usize).max(1);
    let mut sum = [0.0; 2];
    for i in first..(first + count).min(mix.len()) {
        sum[0] += mix.left[i];
        sum[1] += mix.right[i];
    }
    sum.map(|v| v / count as f32)
}
