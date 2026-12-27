//! Decoding against clips that FFmpeg generates here. Frame `n` of a ramp clip is a flat grey with luma `16 + 4n`,
//! so the picture says which frame it is.
//!
//! These are skipped where FFmpeg is missing, unless `MOOXEL_REQUIRE_FFMPEG` is set.

use mx_media::{decode_audio, probe, Decoder, Media, Tools, RATE};
use mx_render::{media::MediaSource, scene::Options, Gpu};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::Command;

fn tools() -> Option<Tools> {
    match Tools::find() {
        Ok(tools) => Some(tools),
        Err(e) => {
            assert!(std::env::var_os("MOOXEL_REQUIRE_FFMPEG").is_none(), "{e}");
            eprintln!("SKIPPED: {e}");
            None
        }
    }
}

/// A folder of generated files, removed afterwards.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("mx-media-test-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn make(&self, tools: &Tools, name: &str, args: &[&str]) -> PathBuf {
        let path = self.0.join(name);
        let status = Command::new(&tools.ffmpeg)
            .args(["-v", "error", "-y"])
            .args(args)
            .arg(&path)
            .status()
            .unwrap();
        assert!(status.success(), "ffmpeg could not make {name}");
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const RAMP: &str = "color=black:s=64x36:r=25:d=2,format=yuv420p,geq=lum='16+4*N':cb=128:cr=128";

fn number(rgba: &[u8]) -> usize {
    (f64::from(rgba[0]) * 219.0 / 255.0 / 4.0).round() as usize
}

fn decoder(tools: &Tools, path: &Path) -> Decoder {
    let info = probe(tools, path).unwrap();
    Decoder::new(tools, path, info.video.unwrap())
}

#[test]
fn every_frame_is_exact_in_any_order() {
    let Some(tools) = tools() else { return };
    let folder = Folder::new("exact");
    let files = [
        folder.make(&tools, "a.mkv", &["-f", "lavfi", "-i", RAMP, "-c:v", "ffv1"]),
        // Long groups with B-frames: seeking has to decode from an earlier key frame.
        folder.make(
            &tools,
            "b.mp4",
            &["-f", "lavfi", "-i", RAMP, "-c:v", "libx264", "-qp", "0", "-g", "50", "-bf", "3"],
        ),
    ];
    for path in files {
        let mut d = decoder(&tools, &path);
        assert_eq!(d.video().times.len(), 50, "{path:?}");
        for index in [0, 1, 2, 30, 31, 7, 49, 0, 25, 24] {
            assert_eq!(number(&d.frame(index).unwrap()), index, "{path:?}");
        }
        // Reading forwards does not start a new process for each frame.
        let before = d.starts();
        for index in 25..50 {
            d.frame(index).unwrap();
        }
        assert!(d.starts() <= before + 1);
    }
}

#[test]
fn two_positions_in_one_file_keep_their_own_processes() {
    let Some(tools) = tools() else { return };
    let folder = Folder::new("two");
    let path = folder.make(&tools, "a.mkv", &["-f", "lavfi", "-i", RAMP, "-c:v", "ffv1"]);
    let mut d = decoder(&tools, &path);
    for step in 0..10 {
        for index in [step, 30 + step] {
            assert_eq!(number(&d.frame(index).unwrap()), index);
        }
    }
    assert_eq!(d.starts(), 2);
}

#[test]
fn variable_frame_rate_uses_each_frames_own_time() {
    let Some(tools) = tools() else { return };
    let folder = Folder::new("vfr");
    // Frames 0..10 are 40 ms apart, then 200 ms apart.
    let filter = format!("{RAMP},settb=1/1000,setpts='if(lt(N,10),N*40,400+(N-10)*200)'");
    let path = folder.make(
        &tools,
        "v.mkv",
        &["-f", "lavfi", "-i", &filter, "-fps_mode", "passthrough", "-c:v", "ffv1"],
    );
    let mut d = decoder(&tools, &path);
    for (seconds, frame) in [(0.0, 0), (0.39, 9), (0.4, 10), (0.59, 10), (0.61, 11), (0.2, 5), (99.0, 49)] {
        let index = d.video().index(seconds);
        assert_eq!(number(&d.frame(index).unwrap()), frame, "at {seconds}");
    }
}

#[test]
fn colour_matrix_and_alpha() {
    let Some(tools) = tools() else { return };
    let folder = Folder::new("colour");
    let red = folder.make(
        &tools,
        "red.mp4",
        &[
            "-f",
            "lavfi",
            "-i",
            "color=red:s=64x36:d=0.2,format=rgb24",
            "-vf",
            "scale=out_color_matrix=bt709,format=yuv420p",
            "-colorspace",
            "bt709",
            "-c:v",
            "libx264",
            "-qp",
            "0",
        ],
    );
    let p = decoder(&tools, &red).frame(0).unwrap();
    assert!(p[0] >= 250 && p[1] <= 5 && p[2] <= 5 && p[3] == 255, "{:?}", &p[..4]);

    let clear = folder.make(
        &tools,
        "a.webm",
        &[
            "-f",
            "lavfi",
            "-i",
            "color=red:s=64x36:d=0.2,format=yuva420p,colorchannelmixer=aa=0.5",
            "-c:v",
            "libvpx-vp9",
            "-pix_fmt",
            "yuva420p",
        ],
    );
    let p = decoder(&tools, &clear).frame(0).unwrap();
    assert!(p[3].abs_diff(128) <= 3, "alpha was lost: {:?}", &p[..4]);
}

#[test]
fn audio_is_stereo_48_kilohertz() {
    let Some(tools) = tools() else { return };
    let folder = Folder::new("audio");
    let path = folder.make(
        &tools,
        "tone.wav",
        &["-f", "lavfi", "-i", "sine=frequency=997:duration=1:sample_rate=44100"],
    );
    let info = probe(&tools, &path).unwrap();
    assert!(info.has_audio && info.video.is_none());
    assert!((info.duration - 1.0).abs() < 0.01);
    let samples = decode_audio(&tools, &path).unwrap();
    assert!((samples.len() as i64 - 2 * i64::from(RATE)).abs() < 200, "{}", samples.len());
    assert!(samples.chunks(2).all(|s| s[0] == s[1]));
    assert!(samples.iter().any(|s| s.abs() > 0.05));
}

#[test]
fn a_playlist_is_refused() {
    let Some(tools) = tools() else { return };
    let folder = Folder::new("playlist");
    let ramp = folder.make(&tools, "a.mkv", &["-f", "lavfi", "-i", RAMP, "-c:v", "ffv1"]);
    let list = folder.0.join("list.txt");
    std::fs::write(&list, format!("ffconcat version 1.0\nfile '{}'\n", ramp.display())).unwrap();
    assert!(probe(&tools, &list).is_err());
}

fn base64(bytes: &[u8]) -> String {
    const SET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in bytes.chunks(3) {
        let n = (0..3).fold(0u32, |n, i| n << 8 | u32::from(*c.get(i).unwrap_or(&0)));
        for i in 0..4 {
            out.push(if i <= c.len() {
                SET[(n >> (18 - 6 * i) & 63) as usize] as char
            } else {
                '='
            });
        }
    }
    out
}

#[test]
fn a_project_renders_its_video_at_clip_time() {
    let Some(tools) = tools() else { return };
    let folder = Folder::new("project");
    let path = folder.make(&tools, "a.mkv", &["-f", "lavfi", "-i", RAMP, "-c:v", "ffv1"]);
    let url = format!("data:video/x-matroska;base64,{}", base64(&std::fs::read(path).unwrap()));
    // Rows are 100 px per second: the clip runs from 1 s to 3 s and starts 0.4 s into the file.
    let video = |id: &str, asset: &str| {
        json!({"id": id, "type": "image", "css": "left:0px;top:0px;width:560px;height:315px", "data": {"assetId": asset},
            "media": {"kind": "video", "w": 64, "h": 36, "data": {"assetId": asset, "vIn": "0.4"}}})
    };
    let doc = json!({"schema": "mooxel.project", "version": 1,
        "assets": [{"id": "v", "name": "a.mkv", "kind": "video", "data": url},
            {"id": "bad", "name": "b", "kind": "video", "data": "data:video/mp4;base64,AAAA"}],
        "doc": {"v": 1, "layers": [video("a", "v"), video("b", "bad")], "duration": 6, "ratio": "16:9 — 1920×1080",
            "bg": {"mode": "solid", "color": "#FFFFFF"}, "p1": {},
            "state": {"c": [{"id": "row-bg", "left": "0px", "width": "600px"},
                {"id": "row-a", "left": "100px", "width": "200px"}, {"id": "row-b", "left": "100px", "width": "200px"}]}}});
    let project = mx_import::import(&doc.to_string()).unwrap();
    let media = Media::new(&tools, &project).unwrap();
    assert_eq!(media.problems.len(), 1, "{:?}", media.problems);
    let a = &project.layers[0].id;
    assert!((media.duration(a).unwrap() - 2.0).abs() < 0.05);

    let gpu = Gpu::new().unwrap();
    // At 1.6 s the source time is 0.4 + 0.6 = 1.0 s: frame 25.
    let out = gpu.render(&project, 1.6, 560, 315, Options::default(), &media).unwrap();
    let centre = (157 * 560 + 280) * 4;
    assert_eq!(number(&out.frame.rgba[centre..]), 25);
}

#[test]
fn a_project_mixes_the_sound_of_its_clips() {
    let Some(tools) = tools() else { return };
    let folder = Folder::new("mix");
    let path = folder.make(&tools, "a.wav", &["-f", "lavfi", "-i", "sine=frequency=440:r=48000:d=2"]);
    let url = format!("data:audio/wav;base64,{}", base64(&std::fs::read(path).unwrap()));
    let doc = json!({"schema": "mooxel.project", "version": 1,
        "assets": [{"id": "s", "name": "a.wav", "kind": "audio", "data": url}],
        "doc": {"v": 1, "duration": 4, "ratio": "16:9 — 1920×1080", "bg": {"mode": "solid", "color": "#FFFFFF"}, "p1": {},
            "layers": [{"id": "a", "type": "image", "css": "width:10px;height:10px",
                "media": {"kind": "audio", "data": {"assetId": "s", "vMuted": "0"}}}],
            "state": {"c": [{"id": "row-bg", "left": "0px", "width": "400px"},
                {"id": "row-a", "left": "100px", "width": "200px"}]}}});
    let project = mx_import::import(&doc.to_string()).unwrap();
    let media = Media::new(&tools, &project).unwrap();
    let mix = mx_audio::mix::mixdown(&project, &media, 0.0, 4.0, false).unwrap();
    let peak = |from: usize, to: usize| mix.audio.left[from..to].iter().fold(0.0f32, |p, v| p.max(v.abs()));
    // The clip runs from 1 s to 3 s. The file is mono and FFmpeg's sine peaks at one eighth, in both channels.
    assert_eq!(peak(0, 48_000), 0.0);
    assert!((peak(48_000, 144_000) - 0.125).abs() < 0.01, "{}", peak(48_000, 144_000));
    assert_eq!(peak(144_000, 192_000), 0.0);
    assert_eq!(mix.audio.left, mix.audio.right);
}

#[test]
fn a_proxy_shows_the_same_frames_and_keeps_the_original_size() {
    let Some(tools) = tools() else { return };
    let folder = Folder::new("proxy");
    let path = folder.make(&tools, "ramp.mp4", &["-f", "lavfi", "-i", RAMP, "-c:v", "libx264", "-qp", "0"]);
    let bytes = std::fs::read(path).unwrap();
    let url = format!("data:video/mp4;base64,{}", base64(&bytes));
    let media = json!({"kind": "video", "data": {"assetId": "s"}});
    let doc = json!({"schema": "mooxel.project", "version": 1,
        "assets": [{"id": "s", "name": "ramp", "kind": "video", "data": url}],
        "doc": {"v": 1, "duration": 2, "layers": [{"id": "v", "type": "image", "css": "", "media": media}], "state": {}}});
    let project = mx_import::import(&doc.to_string()).unwrap();
    let media = Media::with_proxies(&tools, &project, 18).unwrap();
    assert_eq!((media.proxies(), media.problems.len()), (1, 0), "{:?}", media.problems);
    let layer = &project.layers[0].id;
    assert_eq!(media.natural_size(layer), Some((64, 36)));
    // Forwards, then back, which seeks in the proxy.
    for n in [0, 1, 2, 30, 49, 7] {
        let frame = media.frame(layer, n as f64 / 25.0).unwrap().unwrap();
        assert_eq!((frame.width, frame.height), (32, 18));
        assert_eq!(number(&frame.rgba), n, "luma {}", frame.rgba[0]);
    }
}
