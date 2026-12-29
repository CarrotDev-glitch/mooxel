//! Audio as samples, for the mixer.

use crate::{command, Tools};
use std::io::Read;
use std::path::Path;
use std::process::Stdio;

/// Samples per second of decoded audio.
pub const RATE: u32 = 48_000;
/// Two hours of stereo.
const MAX_BYTES: u64 = 2 * 3600 * RATE as u64 * 2 * 4;

fn is_mono(tools: &Tools, path: &Path) -> Result<bool, String> {
    let out = command(&tools.ffprobe)
        .args(["-v", "error", "-protocol_whitelist", "file", "-select_streams", "a:0"])
        .args(["-show_entries", "stream=channels", "-of", "csv=p=0"])
        .arg(path)
        .output()
        .map_err(|e| format!("ffprobe did not start: {e}"))?;
    Ok(String::from_utf8_lossy(&out.stdout).trim().trim_end_matches(',') == "1")
}

/// The first audio stream as interleaved stereo at [`RATE`]. A stream that starts late is padded with silence.
/// Mono goes to both channels at full level, as in the editor (FFmpeg alone would lower it by 3 dB).
pub fn decode_audio(tools: &Tools, path: &Path) -> Result<Vec<f32>, String> {
    let filter = if is_mono(tools, path)? {
        "aresample=async=1:first_pts=0,pan=stereo|c0=c0|c1=c0"
    } else {
        "aresample=async=1:first_pts=0"
    };
    let mut child = command(&tools.ffmpeg)
        .args(["-v", "quiet", "-nostdin", "-protocol_whitelist", "file", "-i"])
        .arg(path)
        .args(["-map", "0:a:0", "-vn", "-af", filter, "-ac", "2", "-ar"])
        .arg(RATE.to_string())
        .args(["-f", "f32le", "pipe:1"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("ffmpeg did not start: {e}"))?;
    let mut bytes = Vec::new();
    let read = match child.stdout.take() {
        Some(out) => out.take(MAX_BYTES + 1).read_to_end(&mut bytes).map_err(|e| e.to_string()),
        None => Err("ffmpeg has no output".into()),
    };
    if read.is_err() || bytes.len() as u64 > MAX_BYTES {
        let _ = child.kill();
        let _ = child.wait();
        read?;
        return Err("the audio is longer than two hours".into());
    }
    if !child.wait().map_err(|e| e.to_string())?.success() {
        return Err("ffmpeg could not decode the audio".into());
    }
    let (samples, _) = bytes.as_chunks::<4>();
    Ok(samples.iter().map(|sample| f32::from_le_bytes(*sample)).collect())
}
