use mx_color::Grade;

#[derive(serde::Deserialize)]
struct Fixture {
    inputs: Vec<[f64; 3]>,
    cases: Vec<Case>,
}

#[derive(serde::Deserialize)]
struct Case {
    name: String,
    grade: Grade,
    out: Vec<[f64; 3]>,
}

#[test]
fn primaries_match_editor() {
    let f: Fixture = serde_json::from_str(include_str!("../../../tests/golden/fixtures/colour.json")).unwrap();
    let mut failed = Vec::new();
    for case in &f.cases {
        assert_eq!(case.out.len(), f.inputs.len());
        let worst = f
            .inputs
            .iter()
            .zip(&case.out)
            .flat_map(|(i, want)| {
                let got = case.grade.apply_primaries(*i);
                (0..3).map(move |c| (got[c] - want[c]).abs())
            })
            .fold(0.0, f64::max);
        println!("{}: {worst:e}", case.name);
        if worst.is_nan() || worst > 1e-6 {
            failed.push(&case.name);
        }
    }
    assert!(failed.is_empty(), "{failed:?}");
}
