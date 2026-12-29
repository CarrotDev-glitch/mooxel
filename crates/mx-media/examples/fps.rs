//! Measures decoding and rendering speed on this machine.
//!
//!     cargo run --release -p mx-media --example fps -- video.mp4 [layers]
//!
//! Each layer shows the same file, stepped a little to the right and down, rendered at 1920x1080.

use mx_media::{Media, Tools};
use mx_render::{media::MediaSource, scene::Options, Gpu};
use serde_json::json;
use std::time::Instant;

fn base64(b: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::new();
    for c in b.chunks(3) {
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

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let path = args.next().ok_or("give a video file, then the number of layers")?;
    let layers: usize = args
        .next()
        .map_or(Ok(1), |v| v.parse().map_err(|_| "the number of layers is not a number"))?;
    let bytes = std::fs::read(&path).map_err(|e| format!("{path}: {e}"))?;
    let url = format!("data:video/mp4;base64,{}", base64(&bytes));
    let list: Vec<_> = (0..layers)
        .map(|i| {
            let css = format!("left:{}px;top:{}px;width:560px;height:315px", i * 10, i * 6);
            let media = json!({"kind": "video", "data": {"assetId": "s", "vMuted": "0"}});
            json!({"id": format!("v{i}"), "type": "image", "css": css, "media": media})
        })
        .collect();
    let doc = json!({"schema": "mooxel.project", "version": 1,
        "assets": [{"id": "s", "name": "video", "kind": "video", "data": url}],
        "doc": {"v": 1, "duration": 600, "ratio": "16:9 — 1920×1080", "bg": {"mode": "solid", "color": "#000000"},
            "p1": {}, "layers": list, "state": {}}});
    let project = mx_import::import(&doc.to_string()).map_err(|e| e.to_string())?;
    let media = Media::new(&Tools::find()?, &project)?;
    if let Some((_, why)) = media.problems.first() {
        return Err(why.clone());
    }
    let gpu = Gpu::new()?;
    println!("GPU: {} ({:?})", gpu.adapter.name, gpu.adapter.backend);

    let id = &project.layers.first().ok_or("no layers were asked for")?.id;
    let info = media.info(id).and_then(|i| i.video.as_ref()).ok_or("the file has no video")?;
    let count = info.times.len().min(60);
    println!("source: {}x{}", info.width, info.height);
    let start = Instant::now();
    for &t in &info.times[..count] {
        media.frame(id, t)?;
    }
    println!("decode: {:.1} ms a frame", start.elapsed().as_secs_f64() * 1000.0 / count as f64);

    // The first frame compiles the shaders.
    gpu.render(&project, 0.0, 1920, 1080, Options::default(), &media)?;
    let start = Instant::now();
    for &t in &info.times[..count] {
        let out = gpu.render(&project, t, 1920, 1080, Options::default(), &media)?;
        if let Some(what) = out.skipped.first() {
            return Err(format!("not drawn: {what}"));
        }
    }
    let ms = start.elapsed().as_secs_f64() * 1000.0 / count as f64;
    println!(
        "render, {layers} layer(s), frames already decoded: {ms:.1} ms a frame, {:.1} fps",
        1000.0 / ms
    );
    Ok(())
}
