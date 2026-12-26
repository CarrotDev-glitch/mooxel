use mx_render::{rects::Rect, resolve::template_at, Gpu};
use std::{fs::File, io::BufReader};

#[test]
fn colour_wipe_matches_reference_frames() {
    let doc = serde_json::from_str(include_str!("../../../tests/golden/projects/builtin-edit-transition.json")).unwrap();
    let gpu = Gpu::new().unwrap();
    for (i, t) in [0.25, 1.0, 1.75].into_iter().enumerate() {
        let path = format!(
            "{}/../../tests/golden/frames/project/builtin-edit-transition@{i}.png",
            env!("CARGO_MANIFEST_DIR")
        );
        let mut decoder = png::Decoder::new(BufReader::new(File::open(path).unwrap()));
        decoder.set_transformations(png::Transformations::ALPHA | png::Transformations::EXPAND);
        let mut reader = decoder.read_info().unwrap();
        let mut want = vec![0; reader.output_buffer_size().unwrap()];
        reader.next_frame(&mut want).unwrap();

        let rects = template_at(t, &doc, 1280, 720).unwrap();
        let got = gpu.rects(1280, 720, &rects).unwrap();
        let mut off = 0;
        for (g, w) in got.rgba.chunks(4).zip(want.chunks(4)) {
            let alpha = u16::from(w[3]);
            let w = [w[0], w[1], w[2]].map(|c| ((u16::from(c) * alpha + 127) / 255) as u8);
            let same = g[..3].iter().zip(w).all(|(a, b)| a.abs_diff(b) <= 2) && g[3].abs_diff(alpha as u8) <= 2;
            off += usize::from(!same);
        }
        println!("frame {i}: {off} pixels outside tolerance");
        assert!(off <= 720, "frame {i}: {off}");
    }
}

#[test]
fn rotated_rectangle_swaps_its_sides() {
    let rect = Rect {
        center: [8.0, 8.0],
        half: [6.0, 2.0],
        radians: std::f32::consts::FRAC_PI_2,
        color: [1.0; 4],
    };
    let frame = Gpu::new().unwrap().rects(16, 16, &[rect]).unwrap();
    let alpha = |x: usize, y: usize| frame.rgba[(y * 16 + x) * 4 + 3];
    assert_eq!((alpha(8, 3), alpha(3, 8)), (255, 0));
}
