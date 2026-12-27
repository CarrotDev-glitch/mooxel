//! Behaviour of video effects, keying, keyed values, stills, solo and the skipped list. There are no editor
//! frames for these.

use mx_model::LayerId;
use mx_render::{
    easing::Wrap,
    media::{MediaSource, Stills},
    scene::{Options, Rendered},
    Frame, Gpu, Part,
};
use serde_json::{json, Value};
use std::sync::OnceLock;

const RED: [u8; 4] = [255, 0, 0, 255];
const WHITE: [u8; 4] = [255, 255, 255, 255];

/// One device per test binary; creating several concurrently has SIGSEGVed on Linux CI.
fn gpu() -> &'static Gpu {
    static GPU: OnceLock<Gpu> = OnceLock::new();
    GPU.get_or_init(|| Gpu::new().unwrap())
}

/// A 64x64 picture: a bright orange square on dark blue, with a green strip down the right side.
fn card() -> Frame {
    let rgba = (0..64u32)
        .flat_map(|y| (0..64u32).map(move |x| (x, y)))
        .flat_map(|(x, y)| match (x, y) {
            (52.., _) => [0, 255, 0, 255],
            (16..40, 16..40) => [250, 180, 90, 255],
            _ => [20, 30, 80, 255],
        })
        .collect();
    Frame {
        width: 64,
        height: 64,
        rgba,
    }
}

fn pixel(f: &Frame, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * f.width + x) * 4) as usize;
    f.rgba[i..i + 4].try_into().unwrap()
}

fn near(got: [u8; 4], want: [u8; 4], tolerance: u8) {
    assert!(
        got.iter().zip(want).all(|(a, b)| a.abs_diff(b) <= tolerance),
        "{got:?} is not {want:?}"
    );
}

fn changed(a: &Frame, b: &Frame) -> usize {
    a.rgba
        .chunks(4)
        .zip(b.rgba.chunks(4))
        .filter(|(p, q)| p.iter().zip(*q).any(|(a, b)| a.abs_diff(*b) > 2))
        .count()
}

fn run(gpu: &Gpu, stack: &Value, part: Part, t: f64) -> Frame {
    gpu.video_effects(&card(), stack, t, part, None).unwrap()
}

#[test]
fn every_video_effect_changes_the_picture() {
    let gpu = gpu();
    let effects = [
        ("blur", json!({})),
        ("sharpen", json!({"amount": 3})),
        ("denoise", json!({"strength": 1})),
        ("grain", json!({})),
        ("glow", json!({})),
        ("bloom", json!({})),
        ("halation", json!({})),
        ("vignette", json!({"amount": 1})),
        ("lens", json!({})),
        ("ca", json!({})),
        ("mosaic", json!({})),
        ("rs", json!({"amount": 1})),
    ];
    for (name, values) in effects {
        let stack = json!({"fx": [{"t": name, "p": values}]});
        let out = run(&gpu, &stack, Part::Effects, 0.0);
        assert!(changed(&card(), &out) > 20, "{name}: {}", changed(&card(), &out));
        let off = json!({"fx": [{"t": name, "p": values, "on": 0}]});
        assert_eq!(changed(&card(), &run(&gpu, &off, Part::Effects, 0.0)), 0, "{name}");
    }
}

#[test]
fn video_effect_keys_and_regions_apply() {
    let gpu = gpu();
    let keyed = json!({"fx": [{"t": "mosaic", "p": {"size": 1}, "k": {"size": [[0, 1], [2, 32]]}}]});
    let start = changed(&card(), &run(&gpu, &keyed, Part::Effects, 0.0));
    let end = changed(&card(), &run(&gpu, &keyed, Part::Effects, 2.0));
    assert!(start == 0 && end > 200, "{start} {end}");
    // A rectangle over the left half, without feather, and its inverse.
    for (inverted, kept) in [(0, 60), (1, 2)] {
        let region = json!({"t": 1, "inv": inverted, "p": {"cx": 0.25, "cy": 0.5, "w": 0.5, "h": 1, "f": 0}});
        let stack = json!({"fx": [{"t": "vignette", "p": {"amount": 1, "size": 0, "soft": 0}, "m": region}]});
        let out = run(&gpu, &stack, Part::Effects, 0.0);
        near(pixel(&out, kept, 2), pixel(&card(), kept, 2), 1);
        assert!(changed(&card(), &out) > 500);
    }
}

#[test]
fn chroma_and_luma_keys_cut_the_picture() {
    let gpu = gpu();
    let chroma = json!({"key": {"mode": "chroma", "col": "#00ff00"}});
    let out = run(&gpu, &chroma, Part::Key, 0.0);
    assert!(pixel(&out, 60, 30)[3] < 10 && pixel(&out, 28, 28)[3] > 245);
    let luma = json!({"key": {"mode": "luma", "p": {"lo": 0.4}}});
    let out = run(&gpu, &luma, Part::Key, 0.0);
    assert!(pixel(&out, 4, 4)[3] < 10 && pixel(&out, 28, 28)[3] > 245);
    let inverted = json!({"key": {"mode": "luma", "inv": 1, "p": {"lo": 0.4}}});
    let out = run(&gpu, &inverted, Part::Key, 0.0);
    assert!(pixel(&out, 4, 4)[3] > 245 && pixel(&out, 28, 28)[3] < 10);
    // The key runs only in its own part.
    assert_eq!(changed(&card(), &run(&gpu, &chroma, Part::Effects, 0.0)), 0);
}

#[test]
fn the_clip_transform_crops_and_pans() {
    let gpu = gpu();
    let crop = json!({"tf": {"p": {"cropR": 0.5}}});
    let out = run(&gpu, &crop, Part::Effects, 0.0);
    assert!(pixel(&out, 48, 30)[3] == 0 && pixel(&out, 16, 30)[3] == 255);
    let pan = json!({"tf": {"p": {"panX": 0.25}}});
    let out = run(&gpu, &pan, Part::Effects, 0.0);
    near(pixel(&out, 44, 28), pixel(&card(), 28, 28), 2);
    assert_eq!(pixel(&out, 4, 28)[3], 0);
}

struct Nothing;

impl MediaSource for Nothing {
    fn frame(&self, _: &LayerId, _: f64) -> Result<Option<Frame>, String> {
        Ok(None)
    }
}

fn render_with(doc: &Value, t: f64, wrap: Wrap) -> Rendered {
    let project = mx_import::import(&doc.to_string()).unwrap();
    gpu().render(&project, t, 560, 315, Options { wrap }, &Nothing).unwrap()
}

fn render(doc: &Value, t: f64) -> Rendered {
    render_with(doc, t, Wrap::Clamp)
}

fn project(layers: Value, state: Value, p1: Value) -> Value {
    let mut state = state;
    if state.get("c").is_none() {
        state["c"] = json!([]);
    }
    let doc = json!({
        "v": 1, "layers": layers, "duration": 6, "ratio": "16:9 — 1920×1080",
        "bg": {"mode": "solid", "color": "#FFFFFF"}, "state": state, "p1": p1
    });
    json!({"schema": "mooxel.project", "version": 1, "doc": doc, "assets": []})
}

/// A 100x100 box at (100, 100).
fn shape(id: &str, style: &str, data: Value) -> Value {
    json!({"id": id, "type": "rectangle", "css": format!("left: 100px; top: 100px; width: 100px; height: 100px; {style}"), "data": data})
}

#[test]
fn keys_loop_and_ping_pong() {
    let key = |t: f64, v: f64| json!({"time": t, "value": v, "ease": "linear"});
    let keys = json!({"s": {"a": {"posX": [key(0.0, 0.0), key(2.0, 50.0)]}}});
    let doc = project(json!([shape("a", "background: #ff0000;", json!({}))]), keys, json!({}));
    // The box's left edge: 280 px at the last key.
    let left = |t: f64, wrap: Wrap| {
        let out = render_with(&doc, t, wrap);
        (0..560).find(|x| pixel(&out.frame, *x, 150) == RED).unwrap()
    };
    assert_eq!(left(3.0, Wrap::Clamp), 280);
    assert_eq!(left(2.5, Wrap::Loop), 70);
    assert_eq!(left(2.5, Wrap::PingPong), 210);
}

#[test]
fn mask_opacity_and_path_keys_apply() {
    let mask = r#"[{"u":"m","mode":"add","pts":[[0,0],[0.5,0],[0.5,1],[0,1]]}]"#;
    let key = |t: f64, v: f64| json!({"time": t, "value": v, "ease": "linear"});
    let right = json!([[0.5, 0], [1, 0], [1, 1], [0.5, 1]]);
    let left = json!([[0, 0], [0.5, 0], [0.5, 1], [0, 1]]);
    let shaped = |t: f64, shape: &Value| json!({"time": t, "value": 0, "ease": "linear", "shape": shape});
    let keys = json!({"s": {"a": {
        "mk:m:o": [key(0.0, 100.0), key(2.0, 0.0)],
        "mk:m:path": [shaped(0.0, &left), shaped(2.0, &right)]
    }}});
    let layer = shape("a", "background: #ff0000;", json!({ "mfMasks": mask }));
    let doc = project(json!([layer]), keys, json!({}));
    let out = render(&doc, 0.0);
    near(pixel(&out.frame, 120, 150), RED, 2);
    near(pixel(&out.frame, 180, 150), WHITE, 0);
    // Half way: the shape has moved a quarter of the box and is half opaque.
    let out = render(&doc, 1.0);
    near(pixel(&out.frame, 110, 150), WHITE, 0);
    near(pixel(&out.frame, 150, 150), [255, 127, 127, 255], 3);
}

#[test]
fn a_soloed_track_hides_the_others() {
    let second = json!({"id": "b", "type": "rectangle", "css": "left: 300px; top: 100px; width: 100px; height: 100px; background: #ff0000;", "data": {}});
    let rows = json!({"c": [
        {"id": "row-bg", "left": "0px", "width": "600px"},
        {"id": "row-a", "left": "0px", "width": "600px"},
        {"id": "row-b", "left": "0px", "width": "600px"}
    ]});
    let layers = json!([shape("a", "background: #ff0000;", json!({})), second]);
    let doc = project(layers, rows, json!({"trk": {"b": {"solo": 1}}}));
    let out = render(&doc, 1.0);
    near(pixel(&out.frame, 150, 150), WHITE, 0);
    near(pixel(&out.frame, 350, 150), RED, 1);
}

#[test]
fn template_effects_follow_their_keys() {
    let doc = json!({
        "schema": "motionforge.template", "version": 2, "canvas": {"ref": [560, 315]},
        "bg": {"mode": "solid", "color": "#ffffff"},
        "layers": [{
            "type": "rectangle", "box": {"x": 0.25, "y": 0.25, "w": 0.5, "h": 0.5}, "style": {"background": "#ff0000"},
            "fx": [{"id": "invert", "p": {"amt": 0}, "keys": {"amt": [[0, 0, "step"], [1, 100, "linear"]]}}]
        }]
    });
    near(pixel(&render(&doc, 0.9).frame, 280, 157), RED, 1);
    near(pixel(&render(&doc, 1.0).frame, 280, 157), [0, 255, 255, 255], 1);
}

#[test]
fn an_embedded_still_is_decoded_and_drawn() {
    let mut png = Vec::new();
    let mut encoder = png::Encoder::new(&mut png, 2, 2);
    encoder.set_color(png::ColorType::Rgba);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&RED.repeat(4)).unwrap();
    writer.finish().unwrap();
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::new();
    for chunk in png.chunks(3) {
        let n = (0..3).fold(0u32, |n, i| n << 8 | u32::from(*chunk.get(i).unwrap_or(&0)));
        for i in 0..4 {
            if i <= chunk.len() {
                text.push(TABLE[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                text.push('=');
            }
        }
    }
    let layer = json!({
        "id": "c", "type": "image", "css": "left: 100px; top: 100px; width: 100px; height: 100px;", "data": {},
        "media": {"kind": "image", "w": 2, "h": 2, "src": format!("data:image/png;base64,{text}"), "data": {}}
    });
    let doc = project(json!([layer]), json!({}), json!({}));
    let project = mx_import::import(&doc.to_string()).unwrap();
    let stills = Stills::new(&project).unwrap();
    let out = gpu().render(&project, 0.0, 560, 315, Options::default(), &stills).unwrap();
    assert_eq!(out.skipped, Vec::<String>::new());
    near(pixel(&out.frame, 150, 150), RED, 1);
}

#[test]
fn what_is_dropped_is_listed() {
    let styled = "background: #ff0000; box-shadow: 0 0 4px lab(0% 0 0);";
    let doc = project(json!([shape("a", styled, json!({}))]), json!({}), json!({}));
    assert_eq!(render(&doc, 0.0).skipped.len(), 1);
    // One outer shadow with a comma inside its colour is nothing to report.
    let fine = "background: #ff0000; border: 2px solid #000000; box-shadow: 0 0 4px rgba(0, 0, 0, 0.5);";
    let doc = project(json!([shape("a", fine, json!({}))]), json!({}), json!({}));
    assert_eq!(render(&doc, 0.0).skipped, Vec::<String>::new());
}
