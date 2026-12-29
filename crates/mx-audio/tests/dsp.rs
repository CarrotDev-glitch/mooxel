//! Against numbers from the editor's own DSP: `audio.json`, `biquad.json` (from the Phase 0 kit) and `mix.json`.

use mx_audio::dsp::{self, coefs, Filter};
use mx_audio::loudness::{duck_curve, measure, true_peak};
use mx_audio::settings::{BandKind, Clip, Duck};
use mx_audio::{gain_to_db, Stereo};
use serde_json::Value;
use std::f64::consts::TAU;

fn fixture(name: &str) -> Value {
    let path = format!("{}/../../tests/golden/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn signal(name: &str, n: usize) -> Vec<f32> {
    let mut s = 1u32;
    let mut noise = move || {
        s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f64::from(s) / 4_294_967_296.0 - 0.5
    };
    (0..n)
        .map(|i| {
            let t = i as f64 / 48_000.0;
            let x = match name {
                "sine997" => 0.1 * (TAU * 997.0 * t).sin(),
                "steps" => [0.02, 0.5, 0.08][(i / 48_000).min(2)] * (TAU * 220.0 * t).sin(),
                "noise" => noise() * 0.6,
                _ => noise() * 0.06 + if t >= 1.0 { 0.2 * (TAU * 440.0 * t).sin() } else { 0.0 },
            };
            x as f32
        })
        .collect()
}

#[test]
fn filters_match() {
    let mut count = 0;
    for case in fixture("biquad.json").as_array().unwrap() {
        let input = &case["in"];
        let filter = match input[0].as_str().unwrap() {
            "hp" => Filter::Band(BandKind::HighPass),
            "lp" => Filter::Band(BandKind::LowPass),
            "ls" => Filter::Band(BandKind::LowShelf),
            "hs" => Filter::Band(BandKind::HighShelf),
            "pk" => Filter::Band(BandKind::Bell),
            "nt" => Filter::Notch,
            other => panic!("unknown filter {other}"),
        };
        let at = |i: usize| input[i].as_f64().unwrap();
        for (got, want) in coefs(filter, at(1), at(2), at(3), at(4))
            .iter()
            .zip(case["out"].as_array().unwrap())
        {
            assert!((got - want.as_f64().unwrap()).abs() < 1e-12, "{input}: {got} != {want}");
        }
        count += 1;
    }
    assert!(count > 100);
}

#[test]
fn effects_and_loudness_match() {
    let f = fixture("audio.json");
    let n = f["samples"].as_u64().unwrap() as usize;
    let stride = f["stride"].as_u64().unwrap() as usize;
    for case in f["cases"].as_array().unwrap() {
        let name = format!("{} {}", case["signal"], case["chain"]);
        let mono = signal(case["signal"].as_str().unwrap(), n);
        let input = Stereo {
            left: mono.clone(),
            right: mono,
        };
        let out = dsp::process(&input, &Clip::from_json(&case["settings"]), 48_000.0);
        assert_eq!(out.len(), n, "{name}");
        let worst = out
            .left
            .iter()
            .step_by(stride)
            .zip(case["left"].as_array().unwrap())
            .map(|(g, w)| (f64::from(*g) - w.as_f64().unwrap()).abs())
            .fold(0.0, f64::max);
        assert!(worst < 2e-6, "{name}: {worst}");
        let Some(want) = case["loudness"].as_object() else { continue };
        let m = measure(&out, 48_000.0);
        let peak = true_peak(&out.left).max(true_peak(&out.right));
        for (key, got) in [
            ("integrated", m.integrated),
            ("momentaryMax", m.momentary_max),
            ("shortTermMax", m.short_term_max),
            ("lra", m.range),
            ("samplePeak", m.sample_peak),
            ("truePeak", gain_to_db(peak)),
        ] {
            if let Some(w) = want[key].as_f64() {
                assert!((got - w).abs() < 1e-4, "{name} {key}: {got} != {w}");
            }
        }
    }
}

#[test]
fn ducking_curve_matches() {
    let f = fixture("mix.json");
    let d = &f["duck"];
    let active: Vec<bool> = d["active"].as_array().unwrap().iter().map(|v| v == 1).collect();
    let at = |k: &str| d["cfg"][k].as_f64().unwrap();
    let cfg = Duck {
        on: true,
        amt: at("amt"),
        thr: -40.0,
        look: at("look"),
        hold: at("hold"),
        atk: at("atk"),
        rel: at("rel"),
    };
    let got = duck_curve(&active, 100.0, &cfg);
    let want = d["gain"].as_array().unwrap();
    assert_eq!(got.len(), want.len());
    for (i, (g, w)) in got.iter().zip(want).enumerate() {
        assert!((f64::from(*g) - w.as_f64().unwrap()).abs() < 1e-6, "{i}: {g} != {w}");
    }
}
