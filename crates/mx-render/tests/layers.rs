//! Behaviour of the compositor, masks and effects on small made-up pictures. No reference frames.

use mx_render::effects::Key;
use mx_render::layer::Layer;
use mx_render::style::{Clip, Filter, Mask, Shape, Style, Transform};
use mx_render::transition::{style, Params, IDS};
use mx_render::{mask, Frame, Gpu};

const N: u32 = 32;

fn solid(c: [u8; 4]) -> Frame {
    Frame {
        width: N,
        height: N,
        rgba: c.repeat((N * N) as usize),
    }
}

fn at(f: &Frame, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * f.width + x) * 4) as usize;
    f.rgba[i..i + 4].try_into().unwrap()
}

fn close(a: [u8; 4], b: [u8; 4]) -> bool {
    a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= 2)
}

const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const NONE: [u8; 4] = [0, 0, 0, 0];

#[test]
fn transforms_clips_masks_and_filters() {
    let gpu = Gpu::new().unwrap();
    let red = solid(RED);
    let draw = |s: Style| gpu.style_layer(&red, &s, 1.0).unwrap();

    assert_eq!(draw(Style::default()).rgba, red.rgba);

    let moved = draw(Style {
        transform: vec![Transform::TranslateX(50.0)],
        ..Style::default()
    });
    assert_eq!(at(&moved, 8, 16)[3], 0);
    assert!(close(at(&moved, 24, 16), RED));

    let flipped = draw(Style {
        transform: vec![Transform::RotateY(90.0)],
        ..Style::default()
    });
    assert!(flipped.rgba.chunks(4).all(|c| c[3] == 0));

    let clipped = draw(Style {
        clip: Some(Clip::Circle(25.0)),
        ..Style::default()
    });
    assert!(close(at(&clipped, 16, 16), RED));
    assert_eq!(at(&clipped, 1, 1)[3], 0);

    let half = Mask {
        shape: Shape::Linear(90.0),
        stops: vec![(50.0, 1.0), (50.0, 0.0)],
        tile: None,
    };
    let masked = draw(Style {
        mask: Some(half),
        ..Style::default()
    });
    assert!(close(at(&masked, 4, 16), RED));
    assert_eq!(at(&masked, 28, 16)[3], 0);

    let inverted = draw(Style {
        filter: vec![Filter::Invert(1.0)],
        ..Style::default()
    });
    assert!(close(at(&inverted, 16, 16), [0, 255, 255, 255]));

    let blurred = draw(Style {
        filter: vec![Filter::Blur(3.0)],
        ..Style::default()
    });
    assert!(close(at(&blurred, 16, 16), RED));
    assert!((60..200).contains(&at(&blurred, 0, 16)[3]));
}

#[test]
fn layers_stack_with_blend_modes_and_mattes() {
    let gpu = Gpu::new().unwrap();
    let (red, blue) = (solid(RED), solid(BLUE));
    let mut top = Layer::new(&blue);
    top.blend = "screen";
    let out = gpu.composite(N, N, [0; 4], &[Layer::new(&red), top], 1.0).unwrap();
    assert!(close(at(&out, 3, 3), [255, 0, 255, 255]));

    let matte: Vec<f32> = (0..N * N).map(|i| if i % N < N / 2 { 1.0 } else { 0.0 }).collect();
    let mut top = Layer::new(&blue);
    top.matte = Some(&matte);
    let out = gpu.composite(N, N, RED, &[top], 1.0).unwrap();
    assert!(close(at(&out, 3, 3), BLUE));
    assert!(close(at(&out, 29, 3), RED));
}

#[test]
fn every_transition_draws_and_ends_on_the_clip() {
    let gpu = Gpu::new().unwrap();
    let red = solid(RED);
    for id in IDS {
        for p in [0.0, 0.5] {
            gpu.style_layer(&red, &style(id, p, 1.0, Params::default()).unwrap(), 1.0).unwrap();
        }
        // The editor stops applying a transition once its length has passed. Glitch relies on that: its
        // own function still dims the clip at p = 1.
        if id == "glitch" {
            continue;
        }
        let end = gpu
            .style_layer(&red, &style(id, 1.0, 1.0, Params::default()).unwrap(), 1.0)
            .unwrap();
        assert!(close(at(&end, 16, 16), RED), "{id}: {:?}", at(&end, 16, 16));
    }
}

#[test]
fn masks_combine_as_in_the_editor() {
    let rect = |x0: f64, x1: f64, mode: &str| serde_json::json!({ "mode": mode, "pts": [[x0, 0.0], [x1, 0.0], [x1, 1.0], [x0, 1.0]] });
    let run = |list: serde_json::Value| mask::coverage(&mask::parse(&list), N, N).unwrap();
    let row = |c: &[f32]| [c[(16 * N + 4) as usize], c[(16 * N + 16) as usize], c[(16 * N + 28) as usize]];
    let add = run(serde_json::json!([rect(0.0, 0.75, "add")]));
    assert_eq!(row(&add), [1.0, 1.0, 0.0]);
    let sub = run(serde_json::json!([rect(0.0, 0.75, "add"), rect(0.0, 0.25, "sub")]));
    assert_eq!(row(&sub), [0.0, 1.0, 0.0]);
    let int = run(serde_json::json!([rect(0.0, 0.75, "add"), rect(0.25, 1.0, "int")]));
    assert_eq!(row(&int), [0.0, 1.0, 0.0]);
    let grown = run(serde_json::json!([{ "e": 6, "pts": [[0.25, 0.25], [0.5, 0.25], [0.5, 0.75], [0.25, 0.75]] }]));
    assert_eq!(grown[(16 * N + 20) as usize], 1.0);
    assert!(mask::coverage(&[], N, N).is_none());
}

#[test]
fn shadow_glow_blur_and_key() {
    let gpu = Gpu::new().unwrap();
    let mut square = solid(NONE);
    for y in 8..16 {
        for x in 8..16 {
            let i = ((y * N + x) * 4) as usize;
            square.rgba[i..i + 4].copy_from_slice(&RED);
        }
    }
    let shadow = gpu.drop_shadow(&square, [8, 8], 0.0, [0, 0, 0, 255]).unwrap();
    assert!(close(at(&shadow, 12, 12), RED));
    assert!(close(at(&shadow, 20, 20), [0, 0, 0, 255]));

    let glow = gpu.glow(&square, 0.0, 8.0, 1.0).unwrap();
    assert!(at(&glow, 18, 12)[3] > 0);
    let blur = gpu.video_blur(&square, 6.0, None).unwrap();
    assert!(at(&blur, 17, 12)[3] > 0);
    assert_eq!(gpu.video_blur(&square, 0.0, None).unwrap().rgba, square.rgba);

    let key = Key {
        luma: false,
        tolerance: 0.3,
        softness: 0.1,
        spill: 0.0,
        low: 0.0,
        high: 1.0,
        luma_softness: 0.1,
        invert: false,
        colour: [0.0, 1.0, 0.0],
    };
    assert_eq!(at(&gpu.key(&solid([0, 255, 0, 255]), key).unwrap(), 3, 3)[3], 0);
    assert_eq!(at(&gpu.key(&solid(RED), key).unwrap(), 3, 3), RED);
}

#[test]
fn rounded_inset_corners_are_elliptical_on_a_wide_box() {
    let gpu = Gpu::new().unwrap();
    let frame = Frame {
        width: 200,
        height: 100,
        rgba: [255, 0, 0, 255].repeat(200 * 100),
    };
    let style = Style {
        clip: Some(Clip::Inset {
            sides: [0.0; 4],
            round: 50.0,
        }),
        ..Style::default()
    };
    // Half the width and half the height make the whole box one ellipse.
    let out = gpu.style_layer(&frame, &style, 1.0).unwrap();
    assert_eq!(at(&out, 20, 15)[3], 0);
    assert_eq!(at(&out, 60, 10)[3], 255);
    assert_eq!(at(&out, 3, 50)[3], 255);
}
