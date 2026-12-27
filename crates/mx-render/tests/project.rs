use mx_render::{media::Stills, rects::Rect, scene::Options, Frame, Gpu};
use std::{fs::File, io::BufReader};

/// The project read through the model and rendered, at 1280x720.
fn render(gpu: &Gpu, text: &str, t: f64) -> Frame {
    let project = mx_import::import(text).unwrap();
    let media = Stills::new(&project).unwrap();
    let out = gpu.render(&project, t, 1280, 720, Options::default(), &media).unwrap();
    assert_eq!(out.skipped, Vec::<String>::new());
    out.frame
}

#[test]
fn colour_wipe_matches_reference_frames() {
    let doc = include_str!("../../../tests/golden/projects/builtin-edit-transition.json");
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

        let got = render(&gpu, doc, t);
        let mut off = 0;
        // Both have straight alpha; colour only matters as far as it shows.
        let premultiplied = |p: &[u8]| [p[0], p[1], p[2]].map(|c| ((u16::from(c) * u16::from(p[3]) + 127) / 255) as u8);
        for (g, w) in got.rgba.chunks(4).zip(want.chunks(4)) {
            let same = premultiplied(g).iter().zip(premultiplied(w)).all(|(a, b)| a.abs_diff(b) <= 2) && g[3].abs_diff(w[3]) <= 2;
            off += usize::from(!same);
        }
        println!("frame {i}: {off} pixels outside tolerance");
        assert!(off <= 720, "frame {i}: {off}");
    }
}

#[test]
fn shapes_appearance_matches_reference_frame() {
    let doc = include_str!("../../../tests/golden/projects/shapes-appearance.json");
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/golden/frames/project/shapes-appearance@0.png"
    );
    let mut decoder = png::Decoder::new(BufReader::new(File::open(path).unwrap()));
    decoder.set_transformations(png::Transformations::ALPHA | png::Transformations::EXPAND);
    let mut reader = decoder.read_info().unwrap();
    let mut want = vec![0; reader.output_buffer_size().unwrap()];
    reader.next_frame(&mut want).unwrap();

    let got = render(&Gpu::new().unwrap(), doc, 0.0);
    let diffs: Vec<u8> = got
        .rgba
        .chunks(4)
        .zip(want.chunks(4))
        .map(|(g, w)| (0..3).map(|i| g[i].abs_diff(w[i])).max().unwrap())
        .collect();
    let over = |n: u8| diffs.iter().filter(|d| **d > n).count();
    let worst = diffs.iter().max().unwrap();
    println!("shapes: {} over 2, {} over 8, worst {worst}", over(2), over(8));
    let heat: Vec<u8> = diffs.iter().flat_map(|d| [d.saturating_mul(16); 3]).collect();
    std::fs::write(std::env::temp_dir().join("shapes.rgb"), heat).ok();
    assert!(over(8) <= 2000);
}

#[test]
fn rotated_rectangle_swaps_its_sides() {
    let rect = Rect {
        center: [8.0, 8.0],
        half: [6.0, 2.0],
        radians: std::f32::consts::FRAC_PI_2,
        color: [1.0; 4],
        style: Default::default(),
    };
    let frame = Gpu::new().unwrap().rects(16, 16, &[rect]).unwrap();
    let alpha = |x: usize, y: usize| frame.rgba[(y * 16 + x) * 4 + 3];
    assert_eq!((alpha(8, 3), alpha(3, 8)), (255, 0));
}
