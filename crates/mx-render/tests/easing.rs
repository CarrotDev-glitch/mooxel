use mx_render::easing::{bezier, ease};
use std::collections::BTreeMap;

#[test]
fn every_engine_easing_matches_the_editor() {
    let f: BTreeMap<String, Vec<f64>> = serde_json::from_str(include_str!("../../../tests/golden/fixtures/easing-engine.json")).unwrap();
    assert!(f.len() >= 34);
    for (name, want) in &f {
        for (i, w) in want.iter().enumerate() {
            let u = i as f64 / 40.0;
            let got = match name.as_str() {
                "custom" => bezier([0.34, 1.3, 0.64, 1.0], u),
                _ => ease(name, u).unwrap_or_else(|| panic!("no easing {name}")),
            };
            assert!((got - w).abs() < 1e-9, "{name} at {u}: {got} != {w}");
        }
    }
}

#[test]
fn easing_fixture_from_phase_0_matches() {
    let f: BTreeMap<String, Vec<[f64; 2]>> = serde_json::from_str(include_str!("../../../tests/golden/fixtures/easing.json")).unwrap();
    let mut failed = Vec::new();
    for (name, points) in &f {
        let worst = points
            .iter()
            .map(|[u, want]| (ease(name, *u).unwrap_or(f64::NAN) - want).abs())
            .fold(0.0, |a: f64, b| if b.is_nan() { f64::NAN } else { a.max(b) });
        if worst.is_nan() || worst > 1e-6 {
            failed.push(format!("{name}: {worst}"));
        }
    }
    assert!(failed.is_empty(), "{failed:?}");
}

#[test]
fn keys_repeat_like_the_editor() {
    use mx_render::easing::{wrap_time, Wrap};
    assert_eq!(wrap_time(0.5, 1.0, 3.0, Wrap::Loop), 0.5);
    assert_eq!(wrap_time(3.5, 1.0, 3.0, Wrap::Clamp), 3.5);
    assert_eq!(wrap_time(3.5, 1.0, 3.0, Wrap::Loop), 1.5);
    assert_eq!(wrap_time(3.5, 1.0, 3.0, Wrap::PingPong), 2.5);
    assert_eq!(wrap_time(5.5, 1.0, 3.0, Wrap::PingPong), 1.5);
}
