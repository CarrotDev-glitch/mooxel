use mx_render::{blend::MODES, compare::max_channel_diff, Frame, Gpu};

#[test]
fn blend_modes_match_reference() {
    let f: serde_json::Value = serde_json::from_str(include_str!("../../../tests/golden/fixtures/blend.json")).unwrap();
    let frame = |v: &serde_json::Value| Frame {
        width: 32,
        height: 8,
        rgba: v.as_array().unwrap().iter().map(|x| x.as_u64().unwrap() as u8).collect(),
    };
    let gpu = Gpu::new().unwrap();
    let (back, src) = (frame(&f["back"]), frame(&f["src"]));
    let cases = f["cases"].as_array().unwrap();
    assert_eq!(cases.len(), MODES.len());
    let mut failed = Vec::new();
    for case in cases {
        let mode = case["mode"].as_str().unwrap();
        let seed = f["seed"].as_u64().unwrap() as u32;
        let got = gpu.blend_seeded(mode, &back, &src, seed).unwrap();
        let diff = max_channel_diff(&got, &frame(&case["out"])).unwrap();
        if diff > 2 {
            failed.push((mode, diff));
        }
    }
    assert!(failed.is_empty(), "{failed:?}");
}
