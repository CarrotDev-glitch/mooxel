//! Platforms without sound output. The same methods as the Windows player, so callers compile.

use mx_audio::clock::{State, Transport};
use mx_audio::Stereo;
use std::convert::Infallible;
use std::sync::Arc;

pub struct Player(Infallible);

impl Player {
    pub fn name(&self) -> Option<&str> {
        match self.0 {}
    }

    pub fn open(_: Transport, _: Arc<Stereo>) -> Result<Self, String> {
        Err("sound output is only supported on Windows".into())
    }

    pub fn control<R>(&self, _: impl FnOnce(&mut Transport) -> R) -> R {
        match self.0 {}
    }

    pub fn set_mix(&self, _: Arc<Stereo>) {
        match self.0 {}
    }

    pub fn state(&self) -> State {
        match self.0 {}
    }

    pub fn time(&self) -> f64 {
        match self.0 {}
    }

    pub fn tick(&self, _: f64) {
        match self.0 {}
    }

    pub fn error(&self) -> Option<String> {
        match self.0 {}
    }

    pub fn moved(&self) -> bool {
        match self.0 {}
    }

    pub fn available() -> bool {
        false
    }

    pub fn transport(&self) -> Transport {
        match self.0 {}
    }
}
