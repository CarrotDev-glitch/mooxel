use mx_render::{compare::max_channel_diff, Frame, Gpu};
use std::{fs::File, io::BufReader, path::Path};

fn load(name: &str) -> Frame {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden/frames").join(name);
    let mut decoder = png::Decoder::new(BufReader::new(File::open(path).unwrap()));
    decoder.set_transformations(png::Transformations::ALPHA | png::Transformations::EXPAND);
    let mut reader = decoder.read_info().unwrap();
    let mut rgba = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut rgba).unwrap();
    assert_eq!(info.color_type, png::ColorType::Rgba);
    Frame {
        width: info.width,
        height: info.height,
        rgba,
    }
}

#[test]
fn solid_colour_matches_reference() {
    let gpu = Gpu::new().expect("no GPU adapter, hardware or software");
    println!("adapter: {} {:?}", gpu.adapter.name, gpu.adapter.backend);
    let want = load("project/builtin-edit-transition@1.png");
    let got = gpu.solid(want.width, want.height, [255, 214, 10, 255]).unwrap();
    assert!(max_channel_diff(&got, &want).unwrap() <= 2);
    let wrong = gpu.solid(want.width, want.height, [255, 211, 10, 255]).unwrap();
    assert!(max_channel_diff(&wrong, &want).unwrap() > 2);
}
