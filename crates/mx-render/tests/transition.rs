use mx_render::transition::{style, Params, IDS};
use serde_json::Value;

/// Splits CSS into words and numbers.
fn tokens(s: &str) -> Vec<Result<f64, String>> {
    s.split(|c: char| " ,()".contains(c))
        .filter(|t| !t.is_empty())
        .map(|t| t.parse().map_err(|_| t.into()))
        .collect()
}

#[test]
fn every_transition_matches_the_editor() {
    let fixture: Value = serde_json::from_str(include_str!("../../../tests/golden/fixtures/transitions.json")).unwrap();
    let ids: Vec<&str> = fixture["ids"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
    assert_eq!(ids, IDS);
    for case in fixture["cases"].as_array().unwrap() {
        let id = case["id"].as_str().unwrap();
        let d = Params::default();
        let get = |k: &str, d: f64| case["params"][k].as_f64().unwrap_or(d);
        let params = Params {
            a: get("a", d.a),
            i: get("i", d.i),
            s: get("s", d.s),
            n: get("n", d.n),
        };
        let (p, side) = (case["p"].as_f64().unwrap(), case["side"].as_f64().unwrap());
        let got = style(id, p, side, params).unwrap().css();
        let want = case["css"].as_object().unwrap();
        let label = format!("{id} p={p} side={side} {params:?}");
        assert_eq!(got.len(), want.len(), "{label}: {got:?} against {want:?}");
        for (key, text) in got {
            let (a, b) = (
                tokens(&text),
                tokens(want[key].as_str().unwrap_or_else(|| panic!("{label}: no {key}"))),
            );
            let same = a.len() == b.len()
                && a.iter().zip(&b).all(|pair| match pair {
                    (Ok(x), Ok(y)) => (x - y).abs() <= 1e-9 * y.abs().max(1.0),
                    (x, y) => x == y,
                });
            assert!(same, "{label} {key}: {text} against {}", want[key]);
        }
    }
}
