use mx_color::{
    cube,
    curves::{Curves, Spline, WIDTH},
    spaces::{gamut_matrix, Cat, Curve, Gamut, SPACES},
};
use serde_json::Value;

fn fixture() -> Value {
    serde_json::from_str(include_str!("../../../tests/golden/fixtures/colour-pipeline.json")).unwrap()
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap()
}

/// Absolute below 1, relative above, because HDR curves reach large linear values.
fn close(got: f64, want: f64, tolerance: f64) -> bool {
    (got - want).abs() <= tolerance * want.abs().max(1.0)
}

#[test]
fn transfer_curves_match_editor() {
    let f = fixture();
    let spaces = f["spaces"].as_array().unwrap();
    assert_eq!(spaces.len(), SPACES.len());
    for (case, (id, curve, gamut)) in spaces.iter().zip(SPACES) {
        assert_eq!(case["id"], id);
        assert_eq!(Curve::from_id(case["curve"].as_str().unwrap()), Some(curve));
        assert_eq!(Gamut::from_id(case["primaries"].as_str().unwrap()), Some(gamut));
        for p in case["decode"].as_array().unwrap() {
            let got = curve.decode(num(&p[0]));
            assert!(close(got, num(&p[1]), 1e-9), "{id} decode {p}: {got}");
        }
        for p in case["encode"].as_array().unwrap() {
            let got = curve.encode(num(&p[0]));
            assert!(close(got, num(&p[1]), 1e-9), "{id} encode {p}: {got}");
        }
    }
}

#[test]
fn gamut_matrices_match_editor() {
    for case in fixture()["matrices"].as_array().unwrap() {
        let gamut = |key: &str| Gamut::from_id(case[key].as_str().unwrap()).unwrap();
        let cat = if case["cat"] == "cat16" { Cat::Cat16 } else { Cat::Bradford };
        let got = gamut_matrix(gamut("from"), gamut("to"), cat);
        for (i, want) in case["m"].as_array().unwrap().iter().enumerate() {
            assert!(close(got[i / 3][i % 3], num(want), 1e-9), "{case}");
        }
    }
}

#[test]
fn splines_match_editor() {
    for case in fixture()["curves"].as_array().unwrap() {
        let points: Vec<[f64; 2]> = serde_json::from_value(case["points"].clone()).unwrap();
        let spline = Spline::new(&points, case["periodic"].as_bool().unwrap()).unwrap();
        for (i, want) in case["out"].as_array().unwrap().iter().enumerate() {
            let x = i as f64 / 60.0 - 0.05;
            assert!(close(spline.eval(x), num(want), 1e-9), "{points:?} at {x}");
        }
    }
}

#[test]
fn curve_table_matches_editor() {
    let f = fixture();
    let curves: Curves = serde_json::from_value(f["texture"]["curves"].clone()).unwrap();
    let table = curves.table().unwrap();
    for s in f["texture"]["samples"].as_array().unwrap() {
        let at = (num(&s["row"]) as usize * WIDTH + num(&s["i"]) as usize) * 4;
        for (c, want) in s["rgba"].as_array().unwrap().iter().enumerate() {
            assert!(close(f64::from(table[at + c]), num(want), 1e-6), "{s}");
        }
    }
}

#[test]
fn cube_files_match_editor() {
    let f = fixture();
    for case in f["luts"].as_array().unwrap() {
        let lut = cube::parse(case["text"].as_str().unwrap()).unwrap();
        assert_eq!(lut.title.as_deref().unwrap_or("file"), case["name"]);
        assert_eq!(u64::from(lut.dimensions), if case["kind"] == 1 { 1 } else { 3 });
        assert_eq!([lut.size, lut.width, lut.height], ["n", "w", "h"].map(|k| num(&case[k]) as usize));
        for i in 0..3 {
            assert_eq!(
                (lut.domain_min[i], lut.domain_max[i]),
                (num(&case["dmin"][i]), num(&case["dmax"][i]))
            );
        }
        let want: Vec<f32> = serde_json::from_value(case["rgba"].clone()).unwrap();
        assert_eq!(lut.rgba, want);
    }
    for bad in f["bad"].as_array().unwrap() {
        assert!(cube::parse(bad.as_str().unwrap()).is_err(), "accepted {bad}");
    }
}
