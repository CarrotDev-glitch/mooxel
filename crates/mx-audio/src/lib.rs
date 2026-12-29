//! Audio: the editor's clip effects, loudness, mixdown, playback clock and waveforms.
//!
//! Stereo at [`RATE`]. Samples are stored as `f32` and filter state as `f64`, as in the editor's JavaScript, so that
//! results match it.

pub mod clock;
pub mod dsp;
pub mod loudness;
pub mod mix;
pub mod settings;
pub mod waveform;

/// Samples per second.
pub const RATE: u32 = 48_000;

/// Left and right channels of equal length.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Stereo {
    pub left: Vec<f32>,
    pub right: Vec<f32>,
}

impl Stereo {
    pub fn silent(len: usize) -> Self {
        Self {
            left: vec![0.0; len],
            right: vec![0.0; len],
        }
    }

    pub fn len(&self) -> usize {
        self.left.len().min(self.right.len())
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn from_interleaved(samples: &[f32]) -> Self {
        let (frames, _) = samples.as_chunks::<2>();
        Self {
            left: frames.iter().map(|s| s[0]).collect(),
            right: frames.iter().map(|s| s[1]).collect(),
        }
    }
}

pub fn db_to_gain(db: f64) -> f64 {
    10f64.powf(db / 20.0)
}

pub fn gain_to_db(gain: f64) -> f64 {
    20.0 * gain.max(1e-12).log10()
}
