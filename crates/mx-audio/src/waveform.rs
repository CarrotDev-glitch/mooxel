//! Peaks for the waveform drawn on a clip.

/// The editor's timeline graph: 50 peaks a second, at most 4000, from the first channel.
pub fn peaks(channel: &[f32], fs: f64) -> Vec<f32> {
    if channel.is_empty() {
        return Vec::new();
    }
    let n = ((channel.len() as f64 / fs * 50.0).ceil() as usize).min(4000);
    let step = (channel.len() / n).max(1);
    let skip = (step >> 6).max(1);
    (0..n)
        .map(|i| {
            let from = (i * step).min(channel.len());
            let to = (from + step).min(channel.len());
            channel[from..to].iter().step_by(skip).fold(0.0f32, |m, v| m.max(v.abs()))
        })
        .collect()
}
