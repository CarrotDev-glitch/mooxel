//! What a file holds, and the time of every video frame.

use crate::{command, Tools};
use serde_json::Value;
use std::path::Path;

/// The containers that are opened. Project files are not trusted, and playlist formats can name other files.
const CONTAINERS: [&str; 10] = ["mov", "matroska", "webm", "avi", "mpegts", "gif", "ogg", "wav", "mp3", "flac"];
/// Largest picture and longest stream accepted.
const MAX_PIXELS: u64 = 8192 * 8192;
const MAX_FRAMES: usize = 2_000_000;

#[derive(Debug, Clone)]
pub struct Info {
    /// Seconds.
    pub duration: f64,
    pub video: Option<Video>,
    pub has_audio: bool,
}

#[derive(Debug, Clone)]
pub struct Video {
    /// The size as displayed: rotation and pixel shape are applied.
    pub width: u32,
    pub height: u32,
    /// The time of each frame in seconds from the start of the file, ascending.
    pub times: Vec<f64>,
    /// The YUV matrix to convert with.
    pub(crate) matrix: &'static str,
    /// The decoder that keeps the alpha channel. FFmpeg's own VP8 and VP9 decoders drop it.
    pub(crate) decoder: Option<&'static str>,
    /// Some pixels may be transparent.
    pub(crate) alpha: bool,
}

impl Video {
    /// The frame on screen at `seconds`: the last one that has started.
    pub fn index(&self, seconds: f64) -> usize {
        self.times.partition_point(|t| *t <= seconds + 1e-4).saturating_sub(1)
    }
}

fn run(tools: &Tools, path: &Path, args: &[&str]) -> Result<String, String> {
    let out = command(&tools.ffprobe)
        .args(["-v", "error", "-protocol_whitelist", "file"])
        .args(args)
        .arg(path)
        .output()
        .map_err(|e| format!("ffprobe did not start: {e}"))?;
    if !out.status.success() {
        return Err(format!("ffprobe: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn seconds(v: &Value) -> Option<f64> {
    v.as_str().and_then(|s| s.parse().ok()).filter(|v: &f64| v.is_finite())
}

pub fn probe(tools: &Tools, path: &Path) -> Result<Info, String> {
    let text = run(tools, path, &["-show_format", "-show_streams", "-of", "json"])?;
    let json: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let format = &json["format"];
    let name = format["format_name"].as_str().unwrap_or("");
    if !name.split(',').any(|n| CONTAINERS.contains(&n)) {
        return Err(format!("unsupported file type: {name}"));
    }
    let streams = json["streams"].as_array().map(Vec::as_slice).unwrap_or_default();
    let has_audio = streams.iter().any(|s| s["codec_type"] == "audio");
    let picture = streams
        .iter()
        .find(|s| s["codec_type"] == "video" && s["disposition"]["attached_pic"] != 1);
    let start = seconds(&format["start_time"]).unwrap_or(0.0);
    let mut duration = seconds(&format["duration"]);
    let video = match picture {
        Some(stream) => {
            let video = video(tools, path, stream, start)?;
            // Recordings made in a browser often store no length.
            if duration.is_none() {
                let n = video.times.len();
                let step = if n > 1 {
                    (video.times[n - 1] - video.times[0]) / (n - 1) as f64
                } else {
                    0.04
                };
                duration = Some(video.times[n - 1] + step);
            }
            Some(video)
        }
        None => None,
    };
    let duration = duration.filter(|d| *d > 0.0).ok_or("the file has no length")?;
    Ok(Info {
        duration,
        video,
        has_audio,
    })
}

fn has_alpha(pixels: &str) -> bool {
    ["yuva", "rgba", "bgra", "argb", "abgr", "gbrap", "ya", "pal8"]
        .iter()
        .any(|kind| pixels.starts_with(kind))
}

fn video(tools: &Tools, path: &Path, stream: &Value, start: f64) -> Result<Video, String> {
    let size = |k: &str| stream[k].as_u64().filter(|v| *v > 0).ok_or("the video has no size");
    let (mut width, mut height) = (size("width")?, size("height")?);
    let coded_height = height;
    if let Some((n, d)) = stream["sample_aspect_ratio"].as_str().and_then(|s| s.split_once(':')) {
        if let (Ok(n @ 1..=10_000), Ok(d @ 1..=10_000)) = (n.parse::<u64>(), d.parse::<u64>()) {
            width = (width.saturating_mul(n) + d / 2) / d;
        }
    }
    let turn = stream["side_data_list"]
        .as_array()
        .and_then(|l| l.iter().find_map(|d| d["rotation"].as_f64()))
        .unwrap_or(0.0);
    if (turn / 90.0).round().rem_euclid(2.0) == 1.0 {
        std::mem::swap(&mut width, &mut height);
    }
    if width == 0 || width.saturating_mul(height) > MAX_PIXELS {
        return Err("the video's size is not supported".into());
    }
    // Untagged video: BT.709 for HD, BT.601 below. Not yet compared with the HTML editor.
    let matrix = match stream["color_space"].as_str().unwrap_or("") {
        "bt709" => "bt709",
        "smpte170m" | "bt470bg" => "bt601",
        "bt2020nc" | "bt2020c" => "bt2020",
        _ if coded_height >= 720 => "bt709",
        _ => "bt601",
    };
    let alpha = stream["tags"]["alpha_mode"].as_str() == Some("1") || stream["tags"]["ALPHA_MODE"].as_str() == Some("1");
    let decoder = match stream["codec_name"].as_str() {
        Some("vp8") if alpha => Some("libvpx"),
        Some("vp9") if alpha => Some("libvpx-vp9"),
        _ => None,
    };

    // Reading packet times needs no decoding, and works for variable frame rates.
    let text = run(
        tools,
        path,
        &["-select_streams", "V:0", "-show_entries", "packet=pts_time,flags", "-of", "csv=p=0"],
    )?;
    let mut times: Vec<f64> = text
        .lines()
        .filter_map(|line| {
            let mut fields = line.split(',');
            let time: f64 = fields.next()?.parse().ok()?;
            // `D` marks a packet that is decoded and thrown away.
            let discarded = fields.next().is_some_and(|f| f.contains('D'));
            (!discarded && time.is_finite()).then_some(time - start)
        })
        .collect();
    times.sort_by(f64::total_cmp);
    times.dedup();
    if times.is_empty() || times.len() > MAX_FRAMES {
        return Err("the video has no usable frames".into());
    }
    Ok(Video {
        width: width as u32,
        height: height as u32,
        times,
        matrix,
        decoder,
        alpha: alpha || has_alpha(stream["pix_fmt"].as_str().unwrap_or("")),
    })
}
