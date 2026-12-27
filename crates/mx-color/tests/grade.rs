use mx_color::grade::{build, Settings, Timeline};
use serde_json::Value;

#[test]
fn grade_builder_and_looks_match_the_editor() {
    let fixture: Value = serde_json::from_str(include_str!("../../../tests/golden/fixtures/grade.json")).unwrap();
    let inputs: Vec<[f64; 3]> = serde_json::from_value(fixture["inputs"].clone()).unwrap();
    for case in fixture["cases"].as_array().unwrap() {
        let label = format!("{} {}", case["grade"], case["timeline"]);
        let g: Settings = serde_json::from_value(case["grade"].clone()).unwrap();
        let tl: Timeline = serde_json::from_value(case["timeline"].clone()).unwrap();
        let p = build(&g, &tl, None).unwrap();
        assert_eq!(p.identity, case["identity"].as_bool().unwrap(), "{label}");
        let named = p.uniforms.named();
        assert_eq!(named.len(), case["uniforms"].as_object().unwrap().len(), "{label}");
        for (name, got) in named {
            let want = case["uniforms"][name].as_array().unwrap_or_else(|| panic!("{label}: no {name}"));
            assert_eq!(got.len(), want.len(), "{label} {name}");
            for (a, b) in got.iter().zip(want) {
                let b = b.as_f64().unwrap_or(f64::from(u8::from(b.as_bool() == Some(true))));
                assert!((a - b).abs() <= 1e-9 * b.abs().max(1.0), "{label} {name}: {a} against {b}");
            }
        }
        let Some(out) = case["out"].as_array() else { continue };
        for (input, want) in inputs.iter().zip(out) {
            let got = p.apply(*input);
            // The editor's CPU copy leaves out the mix amount.
            let mix = p.uniforms.uMix[0];
            for i in 0..3 {
                let w = want[i].as_f64().unwrap();
                let w = input[i] + (w - input[i]) * mix;
                assert!((got[i] - w).abs() < 1e-6, "{label} {input:?}: {got:?} against {want}");
            }
        }
    }
}
