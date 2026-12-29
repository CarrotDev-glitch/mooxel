//! Behaviour of `Gpu::render` on built projects. These check what each feature does, not that it matches the
//! HTML editor: there are no editor frames for them.

use mx_model::LayerId;
use mx_render::{
    media::{MediaSource, Stills},
    scene::{Options, Rendered},
    Frame, Gpu,
};
use serde_json::{json, Value};
use std::sync::OnceLock;

const RED: [u8; 4] = [255, 0, 0, 255];
const WHITE: [u8; 4] = [255, 255, 255, 255];

/// Every media layer is a 40x20 picture: left half red, right half green.
struct Halves;

impl MediaSource for Halves {
    fn frame(&self, _: &LayerId, _: f64) -> Result<Option<Frame>, String> {
        let rgba = (0..20)
            .flat_map(|_| (0..40).flat_map(|x| if x < 20 { RED } else { [0, 255, 0, 255] }))
            .collect();
        Ok(Some(Frame {
            width: 40,
            height: 20,
            rgba,
        }))
    }
}

/// One device for the whole file. Tests that each opened their own crashed (SIGSEGV) once on Linux CI.
fn gpu() -> &'static Gpu {
    static GPU: OnceLock<Gpu> = OnceLock::new();
    GPU.get_or_init(|| Gpu::new().unwrap())
}

fn render(doc: &Value, t: f64) -> Rendered {
    let project = mx_import::import(&doc.to_string()).unwrap();
    gpu().render(&project, t, 560, 315, Options::default(), &Halves).unwrap()
}

fn pixel(out: &Rendered, x: usize, y: usize) -> [u8; 4] {
    let i = (y * out.frame.width as usize + x) * 4;
    out.frame.rgba[i..i + 4].try_into().unwrap()
}

fn near(got: [u8; 4], want: [u8; 4], tolerance: u8) {
    assert!(
        got.iter().zip(want).all(|(a, b)| a.abs_diff(b) <= tolerance),
        "{got:?} is not {want:?}"
    );
}

/// A 6 second project on a 560x315 artboard with a white background. Timeline rows are 100 px per second.
fn project(layers: Value, clips: &[(&str, f64, f64)], extra: Value) -> Value {
    let mut rows = vec![json!({"id": "row-bg", "left": "0px", "width": "600px"})];
    rows.extend(
        clips
            .iter()
            .map(|(id, from, to)| json!({"id": format!("row-{id}"), "left": format!("{}px", from * 100.0), "width": format!("{}px", (to - from) * 100.0)})),
    );
    let mut doc = json!({
        "v": 1, "layers": layers, "duration": 6, "ratio": "16:9 — 1920×1080",
        "bg": {"mode": "solid", "color": "#FFFFFF"}, "state": {"c": rows}, "p1": {}
    });
    for (key, value) in extra.as_object().unwrap() {
        for (k, v) in value.as_object().unwrap() {
            doc[key][k] = v.clone();
        }
    }
    json!({"schema": "mooxel.project", "version": 1, "doc": doc, "assets": []})
}

/// A 100x100 box at (100, 100).
fn shape(id: &str, style: &str, data: Value) -> Value {
    json!({"id": id, "type": "rectangle", "css": format!("left: 100px; top: 100px; width: 100px; height: 100px; {style}"), "data": data})
}

fn clip(id: &str, data: Value) -> Value {
    json!({
        "id": id, "type": "image", "css": "left: 100px; top: 100px; width: 200px; height: 100px;", "data": {},
        "media": {"kind": "video", "w": 40, "h": 20, "data": data}
    })
}

#[test]
fn every_sample_project_renders() {
    let gpu = gpu();
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../mx-import/tests/data");
    let mut count = 0;
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let project = mx_import::import(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let media = Stills::new(&project).unwrap();
        for t in [0.0, 1.5] {
            let out = gpu.render(&project, t, 640, 360, Options::default(), &media);
            let out = out.unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            println!("{} at {t}: {:?}", path.file_name().unwrap().to_string_lossy(), out.skipped);
        }
        count += 1;
    }
    assert!(count > 20);
}

#[test]
fn clip_times_decide_what_shows() {
    let doc = project(
        json!([shape("a", "background: #ff0000;", json!({}))]),
        &[("a", 1.0, 2.0)],
        json!({}),
    );
    near(pixel(&render(&doc, 0.5), 150, 150), WHITE, 0);
    near(pixel(&render(&doc, 1.5), 150, 150), RED, 1);
    near(pixel(&render(&doc, 2.5), 150, 150), WHITE, 0);
}

#[test]
fn position_scale_rotation_and_opacity_keys_apply() {
    let key = |t: f64, v: f64| json!({"time": t, "value": v, "ease": "linear"});
    let keys = json!({"a": {"posX": [key(0.0, 0.0), key(2.0, 50.0)], "opacity": [key(0.0, 50.0)], "scale": [key(0.0, 50.0)]}});
    let doc = project(
        json!([shape("a", "background: #ff0000;", json!({}))]),
        &[],
        json!({"state": {"s": keys}}),
    );
    let out = render(&doc, 2.0);
    // Left edge at half the artboard, shrunk to 50x50 round the centre, half opaque.
    near(pixel(&out, 330, 150), [255, 127, 127, 255], 2);
    near(pixel(&out, 290, 150), WHITE, 0);
    near(pixel(&out, 150, 150), WHITE, 0);
}

#[test]
fn a_picture_is_fitted_masked_and_faded() {
    let doc = project(json!([clip("c", json!({"vFadeIn": "2"}))]), &[("c", 0.0, 6.0)], json!({}));
    let out = render(&doc, 3.0);
    near(pixel(&out, 140, 150), RED, 2);
    near(pixel(&out, 260, 150), [0, 255, 0, 255], 2);
    near(pixel(&render(&doc, 1.0), 140, 150), [255, 127, 127, 255], 2);

    let mask = r#"[{"u":"m","mode":"add","pts":[[0,0],[0.25,0],[0.25,1],[0,1]]}]"#;
    let mut layer = clip("c", json!({}));
    layer["data"] = json!({ "mfMasks": mask });
    let out = render(&project(json!([layer]), &[], json!({})), 0.0);
    near(pixel(&out, 120, 150), RED, 2);
    near(pixel(&out, 260, 150), WHITE, 0);
}

#[test]
fn grade_runs_with_extra_nodes_and_stored_luts() {
    let grey = r#"{"on":1,"sat":-1}"#;
    let doc = project(json!([clip("c", json!({ "vGrade": grey }))]), &[], json!({}));
    let p = pixel(&render(&doc, 0.0), 140, 150);
    assert!(p[0] == p[1] && p[1] == p[2], "{p:?}");

    // The same from a second node.
    let second = r#"{"on":1,"nx":[{"on":1,"sat":-1}]}"#;
    let doc = project(json!([clip("c", json!({ "vGrade": second }))]), &[], json!({}));
    let p = pixel(&render(&doc, 0.0), 140, 150);
    assert!(p[0].abs_diff(p[1]) <= 2 && p[1].abs_diff(p[2]) <= 2, "{p:?}");

    // A 1D LUT that turns every value into its inverse: 2 entries of 16-bit RGB, white then black.
    let packed = json!({"id": "inv", "kind": 1, "n": 2, "dmin": [0, 0, 0], "dmax": [1, 1, 1], "w": 2, "h": 1, "d": "////////AAAAAAAA"});
    let grade = r#"{"on":1,"lut":{"id":"inv","amt":1}}"#;
    let doc = project(
        json!([clip("c", json!({ "vGrade": grade }))]),
        &[],
        json!({"p1": {"color": {"luts": {"inv": packed}, "cm": {"ws": "display", "out": "rec709"}}}}),
    );
    let out = render(&doc, 0.0);
    assert_eq!(out.skipped, Vec::<String>::new());
    near(pixel(&out, 140, 150), [0, 255, 255, 255], 3);
}

#[test]
fn looks_are_applied_by_name() {
    use mx_color::{grade::Settings, project};
    let current: Settings = serde_json::from_value(json!({"cs": "srgb"})).unwrap();
    let names = project::look_names();
    assert_eq!(names.len(), 11);
    for name in &names {
        let look = project::apply_look(&current, name).unwrap();
        assert_eq!(look.cs, "srgb", "{name}");
    }
    assert!(project::apply_look(&current, "nothing").is_none());
}

#[test]
fn layer_effects_and_css_filters_apply_in_order() {
    let data = json!({"mfx": r#"[{"u":"e","id":"invert","on":true,"p":{"amt":100}}]"#, "mfxBase": ""});
    let doc = project(json!([shape("a", "background: #ff0000;", data)]), &[], json!({}));
    near(pixel(&render(&doc, 0.0), 150, 150), [0, 255, 255, 255], 2);
    let doc = project(
        json!([shape("a", "background: #ff0000; filter: blur(4px);", json!({}))]),
        &[],
        json!({}),
    );
    let p = pixel(&render(&doc, 0.0), 100, 150);
    assert!(p[1] > 60 && p[1] < 200, "the edge should be soft: {p:?}");
}

#[test]
fn a_video_effect_can_be_limited_to_the_clip_mask() {
    let stack = r#"{"on":1,"fx":[{"t":"mosaic","p":{"size":100},"on":1,"m":{"t":4}}]}"#;
    let mask = r#"[{"u":"m","mode":"add","pts":[[0,0],[0.25,0],[0.25,1],[0,1]]}]"#;
    let mut layer = clip("c", json!({ "vFx": stack }));
    layer["data"] = json!({ "mfMasks": mask });
    let out = render(&project(json!([layer]), &[], json!({})), 0.0);
    // The mask now limits the effect instead of cutting the layer: the far side stays.
    near(pixel(&out, 260, 150), [0, 255, 0, 255], 2);
    assert_ne!(pixel(&out, 120, 150), RED);
}

#[test]
fn a_matte_cuts_and_hides_its_source() {
    let matte = r#"[{"u":"t","s":"small","m":"a","h":1}]"#;
    let small = json!({"id": "small", "type": "rectangle", "css": "left: 100px; top: 100px; width: 40px; height: 40px; background: #0000ff;", "data": {}});
    let doc = project(
        json!([shape("a", "background: #ff0000;", json!({ "mfMatte": matte })), small]),
        &[],
        json!({}),
    );
    let out = render(&doc, 0.0);
    near(pixel(&out, 120, 120), RED, 2);
    near(pixel(&out, 180, 180), WHITE, 0);
}

#[test]
fn blend_modes_come_from_the_layer_and_its_keys() {
    let top = shape("b", "background: #00ff00;", json!({"mfBlend": "multiply"}));
    let doc = project(json!([shape("a", "background: #ff0000;", json!({})), top]), &[], json!({}));
    near(pixel(&render(&doc, 0.0), 150, 150), [0, 0, 0, 255], 2);
}

#[test]
fn a_dip_over_another_clip_passes_through_both() {
    let under = clip("a", json!({}));
    let over = clip("b", json!({"vTrIn": "dip", "vTrDurIn": "2", "vTrEIn": "lin"}));
    let doc = project(json!([under, over]), &[("a", 0.0, 5.0), ("b", 1.0, 6.0)], json!({}));
    // A quarter in: the old clip is half way to black.
    near(pixel(&render(&doc, 1.5), 140, 150), [128, 0, 0, 255], 3);
    // Half way: black. Three quarters: the new clip is half way up.
    near(pixel(&render(&doc, 2.0), 140, 150), [0, 0, 0, 255], 3);
    near(pixel(&render(&doc, 2.5), 140, 150), [128, 0, 0, 255], 3);
}

#[test]
fn template_paths_backgrounds_and_later_phases() {
    let doc = json!({
        "schema": "motionforge.template", "version": 2, "canvas": {"ref": [560, 315]},
        "bg": {"mode": "gradient", "angle": 90, "stops": [{"color": "#000000", "pos": 0}, {"color": "#ffffff", "pos": 100}]},
        "layers": [
            {"type": "rectangle", "box": {"x": 0.25, "y": 0.25, "w": 0.5, "h": 0.5}, "path": "M0 0 L100 0 L0 100 Z",
             "style": {"background": "#ff0000"}, "stroke": {"style": "solid", "width": 4, "color": "#00ff00"}},
            {"type": "text", "name": "Title", "box": {"x": 0, "y": 0, "w": 0.5}, "style": {}}
        ]
    });
    let out = render(&doc, 0.0);
    assert!(pixel(&out, 2, 10)[0] < 10 && pixel(&out, 557, 10)[0] > 245);
    near(pixel(&out, 200, 120), RED, 2);
    near(pixel(&out, 140, 160), [0, 255, 0, 255], 2);
    assert!(pixel(&out, 380, 220) != RED);
    assert_eq!(out.skipped, ["Title: text (Phase 6)"]);
}

/// Renders one box with `style` and `data` and checks that nothing was left out.
fn drawn(style: &str, data: Value) -> Rendered {
    let out = render(&project(json!([shape("a", style, data)]), &[], json!({})), 0.0);
    assert_eq!(out.skipped, Vec::<String>::new());
    out
}

#[test]
fn further_and_inset_box_shadows_are_drawn() {
    // Hard shadows: red to the right on top, then blue further right and below.
    let two = "background: #00ff00; box-shadow: 20px 0 0 #ff0000, 40px 0 0 #0000ff;";
    let out = drawn(two, json!({}));
    near(pixel(&out, 210, 150), RED, 2);
    near(pixel(&out, 230, 150), [0, 0, 255, 255], 2);
    near(pixel(&out, 150, 150), [0, 255, 0, 255], 2);
    // Spread grows the shadow all round.
    let out = drawn("background: #00ff00; box-shadow: 0 0 0 10px #ff0000;", json!({}));
    near(pixel(&out, 95, 150), RED, 2);
    near(pixel(&out, 85, 150), WHITE, 0);
    // An inset shadow lies on the fill, inside the border.
    let inset = "background: #00ff00; border: 4px solid #000000; box-shadow: inset 20px 0 0 #ff0000;";
    let out = drawn(inset, json!({}));
    near(pixel(&out, 102, 150), [0, 0, 0, 255], 2);
    near(pixel(&out, 114, 150), RED, 2);
    near(pixel(&out, 150, 150), [0, 255, 0, 255], 2);
}

#[test]
fn line_borders_show_the_fill_between_their_marks() {
    let out = drawn("background: #00ff00; border: 9px double #ff0000;", json!({}));
    near(pixel(&out, 101, 150), RED, 2);
    near(pixel(&out, 104, 150), [0, 255, 0, 255], 2);
    near(pixel(&out, 107, 150), RED, 2);
    for kind in ["dashed", "dotted"] {
        let out = drawn(&format!("background: #00ff00; border: 6px {kind} #ff0000;"), json!({}));
        let top: Vec<[u8; 4]> = (100..200).map(|x| pixel(&out, x, 103)).collect();
        assert!(top.iter().any(|p| p[0] > 240) && top.iter().any(|p| p[1] > 240), "{kind}");
    }
}

#[test]
fn a_motion_path_moves_the_layer() {
    // Half way along a straight path across the 560x315 artboard.
    let path = json!({"pts": [[0.25, 0.5], [0.75, 0.5]], "ease": "linear", "dur": 2}).to_string();
    let doc = project(
        json!([shape("a", "background: #ff0000;", json!({"mfMpath": path}))]),
        &[],
        json!({}),
    );
    let out = render(&doc, 1.0);
    assert_eq!(out.skipped, Vec::<String>::new());
    near(pixel(&out, 280, 157), RED, 1);
    near(pixel(&out, 332, 157), WHITE, 0);
    near(pixel(&render(&doc, 2.0), 420, 157), RED, 1);
}

#[test]
fn a_matte_source_is_hidden_unless_told_otherwise() {
    let small = json!({"id": "small", "type": "rectangle", "css": "left: 250px; top: 100px; width: 40px; height: 40px; background: #0000ff;", "data": {}});
    for (hide, seen) in [(json!(null), WHITE), (json!(0), [0, 0, 255, 255])] {
        let mut matte = json!([{"s": "small", "m": "a"}]);
        if !hide.is_null() {
            matte[0]["h"] = hide;
        }
        let big = shape("a", "background: #ff0000;", json!({"mfMatte": matte.to_string()}));
        let out = render(&project(json!([small, big]), &[], json!({})), 0.0);
        near(pixel(&out, 270, 120), seen, 1);
    }
}

#[test]
fn a_box_gradient_paints_every_stop() {
    let fill = "background: linear-gradient(90deg, #000000 0%, #000000 20%, #ff0000 40%, #00ff00 60%, #0000ff 80%, #ffffff 100%);";
    let out = render(&project(json!([shape("a", fill, json!({}))]), &[], json!({})), 0.0);
    assert!(out.skipped.is_empty(), "{:?}", out.skipped);
    // The box runs from 100 to 200, so these sit on the third to fifth stops.
    near(pixel(&out, 140, 150), RED, 8);
    near(pixel(&out, 160, 150), [0, 255, 0, 255], 8);
    near(pixel(&out, 180, 150), [0, 0, 255, 255], 8);
}

#[test]
fn a_transform_turns_about_the_anchor_point() {
    // Doubled about its top left corner, the box covers 100 to 300 each way. About its centre it would be 50 to 250.
    for origin in ["0% 0%", "0px 0px", "left top", "top left"] {
        let out = drawn(
            &format!("background: #ff0000; transform: scale(2); transform-origin: {origin};"),
            json!({}),
        );
        near(pixel(&out, 290, 290), RED, 1);
        near(pixel(&out, 75, 150), WHITE, 0);
    }
}

#[test]
fn a_matte_source_outside_its_clip_still_cuts() {
    let matte = r#"[{"u":"t","s":"small","m":"a"}]"#;
    let big = shape("a", "background: #ff0000;", json!({ "mfMatte": matte }));
    let small = |css: &str| json!({"id": "small", "type": "rectangle", "css": format!("left: 100px; top: 100px; width: 40px; height: 40px; background: #0000ff; {css}"), "data": {}});
    let doc = |css: &str| project(json!([big, small(css)]), &[("small", 3.0, 6.0)], json!({}));
    let out = render(&doc(""), 1.0);
    near(pixel(&out, 120, 120), RED, 2);
    near(pixel(&out, 180, 180), WHITE, 0);
    // `display: none` empties the matte.
    near(pixel(&render(&doc("display: none;"), 1.0), 120, 120), WHITE, 0);
}

/// A mid grey picture: saturated test colours clip back to themselves through most grades.
struct Grey;

impl MediaSource for Grey {
    fn frame(&self, _: &LayerId, _: f64) -> Result<Option<Frame>, String> {
        let rgba = [100, 100, 100, 255].repeat(40 * 20);
        Ok(Some(Frame {
            width: 40,
            height: 20,
            rgba,
        }))
    }
}

/// The middle of a grey clip, with nothing left out.
fn grey(doc: &Value) -> [u8; 4] {
    let project = mx_import::import(&doc.to_string()).unwrap();
    let out = gpu().render(&project, 0.0, 560, 315, Options::default(), &Grey).unwrap();
    assert_eq!(out.skipped, Vec::<String>::new());
    pixel(&out, 200, 150)
}

#[test]
fn a_project_input_space_grades_video_but_not_stills() {
    let extra = json!({"p1": {"color": {"cm": {"dcs": "slog3"}}}});
    let video = clip("c", json!({}));
    let mut still = video.clone();
    still["media"]["kind"] = json!("image");
    assert_ne!(grey(&project(json!([video]), &[], extra.clone()))[0], 100);
    near(grey(&project(json!([still]), &[], extra)), [100, 100, 100, 255], 1);
}

#[test]
fn a_project_without_colour_data_grades_with_the_defaults() {
    let video = clip("c", json!({"vGrade": r#"{"con":0.8}"#}));
    let at = |extra: Value| grey(&project(json!([video]), &[], extra));
    let defaults = json!({"p1": {"color": {"cm": {"ws": "dwg", "out": "rec709"}}}});
    let display = json!({"p1": {"color": {"cm": {"ws": "display", "out": "rec709"}}}});
    assert_eq!(at(json!({})), at(defaults));
    assert_ne!(at(json!({})), at(display));
}

/// Columns of red, then blue, three quarters and one quarter.
struct Split(u32, u32);

impl MediaSource for Split {
    fn frame(&self, _: &LayerId, _: f64) -> Result<Option<Frame>, String> {
        let mut rgba = Vec::new();
        for _ in 0..self.1 {
            for x in 0..self.0 {
                rgba.extend(if x < self.0 / 4 * 3 { RED } else { [0, 0, 255, 255] });
            }
        }
        Ok(Some(Frame {
            width: self.0,
            height: self.1,
            rgba,
        }))
    }
}

/// A 200x100 box at (100, 100) holding a [`Split`] picture.
fn split(picture: Split, css: &str, props: Value) -> Rendered {
    let mut layer = clip("c", json!({}));
    layer["css"] = json!(format!("left: 100px; top: 100px; width: 200px; height: 100px; {css}"));
    layer["data"] = json!({ "vidProps": props.to_string() });
    let project = mx_import::import(&project(json!([layer]), &[], json!({})).to_string()).unwrap();
    gpu().render(&project, 0.0, 560, 315, Options::default(), &picture).unwrap()
}

#[test]
fn a_picture_is_fitted_flipped_and_cut_to_its_box() {
    const BLUE: [u8; 4] = [0, 0, 255, 255];
    // Twice as wide as the box: contained, it leaves bands above and below.
    let out = split(Split(400, 100), "", json!({}));
    near(pixel(&out, 120, 150), RED, 1);
    near(pixel(&out, 280, 150), BLUE, 1);
    near(pixel(&out, 120, 110), WHITE, 0);
    // Covering, the sides are cut off instead, and `px` picks the side.
    let out = split(Split(400, 100), "", json!({"fit": "cover", "px": 0}));
    near(pixel(&out, 120, 110), RED, 1);
    near(pixel(&out, 280, 110), RED, 1);
    let out = split(Split(400, 100), "", json!({"fit": "cover", "px": 100}));
    near(pixel(&out, 120, 110), RED, 1);
    near(pixel(&out, 280, 110), BLUE, 1);
    // Flipped across.
    let out = split(Split(40, 20), "", json!({"fit": "fill", "fh": true}));
    near(pixel(&out, 120, 150), BLUE, 1);
    near(pixel(&out, 280, 150), RED, 1);
    // Round corners cut the picture, and nothing paints outside the box.
    let out = split(Split(40, 20), "border-radius: 30px;", json!({"fit": "fill"}));
    near(pixel(&out, 101, 101), WHITE, 0);
    near(pixel(&out, 150, 101), RED, 1);
    near(pixel(&out, 99, 150), WHITE, 0);
}

#[test]
fn a_picture_too_large_for_the_gpu_is_still_drawn() {
    // Wider than any texture the device allows by default.
    let out = split(Split(9000, 8), "", json!({"fit": "fill"}));
    near(pixel(&out, 120, 150), RED, 1);
    near(pixel(&out, 280, 150), [0, 0, 255, 255], 1);
}
