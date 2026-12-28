//! Milliseconds a frame for one layer with each kind of effect, at 1600x900.
//! `cargo run --release -p mx-render --example effects_time`

use mx_model::LayerId;
use mx_render::{media::MediaSource, scene::Options, Frame, Gpu};
use serde_json::{json, Value};
use std::time::Instant;

struct Picture;

impl MediaSource for Picture {
    fn frame(&self, _: &LayerId, _: f64) -> Result<Option<Frame>, String> {
        let (width, height) = (960, 540);
        let rgba = (0..width * height)
            .flat_map(|i| [(i % 251) as u8, (i / 960 % 241) as u8, 90, 255])
            .collect();
        Ok(Some(Frame { width, height, rgba }))
    }
}

fn main() {
    let gpu = Gpu::new().unwrap();
    println!("{} {:?}", gpu.adapter.name, gpu.adapter.backend);
    let mask = |feather: u32| json!({"mfMasks": format!(r#"[{{"u":"m","mode":"add","f":{feather},"pts":[[0.1,0.1],[0.9,0.1],[0.9,0.9],[0.1,0.9]]}}]"#)});
    let video = |data: Value, style: &str| {
        json!({"id": "a", "type": "image", "css": format!("left: 160px; top: 90px; width: 1600px; height: 900px; {style}"),
            "data": data, "media": {"kind": "video", "w": 960, "h": 540, "data": {}}})
    };
    let shape = |style: &str| json!({"id": "a", "type": "rectangle", "css": format!("left: 360px; top: 190px; width: 1200px; height: 700px; background: rgb(200, 40, 40); {style}"), "data": {}});
    let shadow = "filter: drop-shadow(10px 12px 24px rgba(0, 0, 0, 0.6));";
    let cases = [
        ("video", video(json!({}), "")),
        ("video, drop shadow", video(json!({}), shadow)),
        ("video, mask", video(mask(0), "")),
        ("video, feathered mask", video(mask(60), "")),
        ("shape", shape("")),
        ("shape, box shadow", shape("box-shadow: 0px 12px 40px rgba(0, 0, 0, 0.6);")),
        ("shape, drop shadow", shape(shadow)),
        ("shape, blur", shape("filter: blur(12px);")),
    ];
    let only = std::env::args().nth(1);
    for (name, layer) in cases {
        if only.as_deref().is_some_and(|only| only != name) {
            continue;
        }
        let rows = json!([{"id": "row-bg", "left": "0px", "width": "600px"}, {"id": "row-a", "left": "0px", "width": "600px"}]);
        let doc = json!({"schema": "mooxel.project", "version": 1, "assets": [], "doc": {
            "v": 1, "layers": [layer], "duration": 6, "ratio": "16:9 — 1920×1080",
            "bg": {"mode": "solid", "color": "#FFFFFF"}, "state": {"c": rows}, "p1": {}}});
        let project = mx_import::import(&doc.to_string()).unwrap();
        let draw = |t: f64| {
            let (_, skipped) = gpu.draw(&project, t, 1600, 900, Options::default(), &Picture).unwrap();
            assert!(skipped.is_empty(), "{skipped:?}");
            gpu.wait().unwrap();
        };
        draw(0.0);
        let start = Instant::now();
        let frames = 2;
        for i in 1..=frames {
            draw(f64::from(i) / 60.0);
        }
        println!("{name:24} {:8.1} ms", start.elapsed().as_secs_f64() * 1000.0 / f64::from(frames));
    }
}
