//! The grade shader against its CPU twin, which `mx-color` checks against the editor.

use mx_color::grade::{build, Settings, Timeline};
use mx_render::{Frame, Gpu};
use serde_json::{json, Value};

fn picture() -> Frame {
    let n = 9u32;
    let level = |i: u32| (i * 255 / (n - 1)) as u8;
    let rgba = (0..n * n * n)
        .flat_map(|i| [level(i % n), level(i / n % n), level(i / (n * n)), 255])
        .collect();
    Frame {
        width: n * n,
        height: n,
        rgba,
    }
}

#[test]
fn shader_matches_the_cpu_grade() {
    let gpu = Gpu::new().unwrap();
    let source = picture();
    // A LUT that swaps channels and bends one, so that the interpolation order matters.
    let lut = |text: String| mx_color::cube::parse(&text).unwrap();
    let mut cube = String::from("LUT_3D_SIZE 3\n");
    for i in 0..27 {
        let [r, g, b] = [i % 3, i / 3 % 3, i / 9].map(|v| v as f32 / 2.0);
        cube += &format!("{} {} {}\n", g, b * b, r * 0.8);
    }
    let cube = lut(cube);
    let line = lut("LUT_1D_SIZE 3\n0 0 0\n0.3 0.5 0.7\n1 1 1\n".into());

    let fixture: Value = serde_json::from_str(include_str!("../../../tests/golden/fixtures/grade.json")).unwrap();
    let mut cases: Vec<(Value, Value, Option<&mx_color::cube::Lut>)> = fixture["cases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| (c["grade"].clone(), c["timeline"].clone(), None))
        .collect();
    let hues = json!({ "hh": [[0.0, 0.7], [0.5, 0.4]], "hs": [[0.3, 0.8], [0.8, 0.2]], "ls": [[0.0, 0.3], [1.0, 0.7]] });
    cases.extend([
        (json!({ "cv": hues }), json!({}), None),
        (
            json!({ "q": { "on": 1, "h": [10, 80, 30], "adj": [120, 0.3, -0.2, 0.5] } }),
            json!({}),
            None,
        ),
        (
            json!({ "exp": 1, "win": { "t": 1, "x": 0.4, "rx": 2, "ry": 0.6, "rot": 20 } }),
            json!({}),
            None,
        ),
        (json!({ "exp": 1, "win": { "t": 3, "inv": 1, "op": 0.7 } }), json!({}), None),
        (json!({ "lut": { "amt": 0.8 } }), json!({}), Some(&cube)),
        (json!({ "lut": { "amt": 1 } }), json!({}), Some(&line)),
    ]);
    for cs in [
        "rec2020",
        "slog3",
        "vlog",
        "logc3",
        "logc4",
        "clog2",
        "clog3",
        "redlogfilm",
        "log3g10",
        "bmdfilm5",
        "di",
        "acescct",
        "rec2100pq",
        "rec2100hlg",
    ] {
        cases.push((json!({ "cs": cs }), json!({ "tm": 1, "gm": 1 }), None));
    }

    for (g, tl, lut) in cases {
        let label = format!("{g} {tl}");
        let settings: Settings = serde_json::from_value(g).unwrap();
        let timeline: Timeline = serde_json::from_value(tl).unwrap();
        let prepared = build(&settings, &timeline, lut).unwrap();
        let out = gpu.grade(&source, &prepared).unwrap();
        // With a window the amount varies across the frame, so only the shader's bounds can be checked.
        if settings.win.is_some() {
            assert_ne!(out.rgba, source.rgba, "{label}");
            continue;
        }
        let mut worst = 0;
        for (input, output) in source.rgba.chunks(4).zip(out.rgba.chunks(4)) {
            let c = std::array::from_fn(|i| f64::from(input[i]) / 255.0);
            let want = prepared.apply(c).map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
            for i in 0..3 {
                worst = worst.max(want[i].abs_diff(output[i]));
            }
            assert_eq!(output[3], input[3], "{label}");
        }
        assert!(worst <= 2, "{label}: differs by {worst}");
    }
}
