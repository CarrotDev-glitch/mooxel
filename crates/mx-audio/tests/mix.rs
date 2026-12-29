//! Mixdown from project data, the playback clock and waveforms.

use mx_audio::clock::{State, Transport};
use mx_audio::mix::{mixdown, AudioSource};
use mx_audio::{waveform, Stereo};
use mx_model::{LayerId, Project};
use serde_json::{json, Value};
use std::collections::BTreeMap;

struct Sources(BTreeMap<LayerId, Stereo>);

impl AudioSource for Sources {
    fn audio(&self, layer: &LayerId) -> Result<Option<&Stereo>, String> {
        Ok(self.0.get(layer))
    }
}

/// A constant level, so that a sample of the mix reads as the gain applied to it.
fn level(value: f32, seconds: usize) -> Stereo {
    Stereo {
        left: vec![value; seconds * 48_000],
        right: vec![value; seconds * 48_000],
    }
}

fn sources() -> Sources {
    Sources([("a", 0.5), ("b", 0.25)].map(|(id, v)| (LayerId(id.into()), level(v, 6))).into())
}

/// Two audio clips on a 6 s timeline, rows at 100 px a second: `a` over all of it, `b` from 2 s to 4 s.
fn project(a: Value, b: Value, p1: Value) -> Project {
    let layer = |id: &str, data: &Value| {
        json!({"id": id, "type": "image", "css": "width:10px;height:10px",
            "media": {"kind": "audio", "data": data}})
    };
    let row = |id: &str, left: u32, width: u32| json!({"id": id, "left": format!("{left}px"), "width": format!("{width}px")});
    let doc = json!({"schema": "mooxel.project", "version": 1, "assets": [],
        "doc": {"v": 1, "duration": 6, "ratio": "16:9 — 1920×1080", "bg": {"mode": "solid", "color": "#FFFFFF"}, "p1": p1,
            "layers": [layer("a", &a), layer("b", &b)],
            "state": {"c": [row("row-bg", 0, 600), row("row-a", 0, 600), row("row-b", 200, 200)]}}});
    mx_import::import(&doc.to_string()).unwrap()
}

/// Left channel at a time.
fn at(project: &Project, t: f64) -> f64 {
    let mix = mixdown(project, &sources(), 0.0, 6.0, false).unwrap();
    f64::from(mix.audio.left[(t * 48_000.0) as usize])
}

fn close(got: f64, want: f64) {
    assert!((got - want).abs() < 2e-3, "{got} != {want}");
}

fn on() -> Value {
    json!({"vMuted": "0"})
}

#[test]
fn clips_are_summed_where_they_sit() {
    let p = project(on(), on(), json!({}));
    close(at(&p, 1.0), 0.5);
    close(at(&p, 3.0), 0.75);
    close(at(&p, 5.0), 0.5);
    // A range that starts inside the timeline lines up with it.
    let part = mixdown(&p, &sources(), 3.0, 5.0, false).unwrap().audio;
    assert_eq!(part.len(), 96_000);
    close(f64::from(part.left[24_000]), 0.75);
    close(f64::from(part.left[72_000]), 0.5);
}

#[test]
fn mute_solo_volume_and_the_mixer() {
    // Muted unless `vMuted` is "0".
    close(at(&project(on(), json!({}), json!({})), 3.0), 0.5);
    close(at(&project(json!({"vMuted": "0", "vVol": "50"}), json!({}), json!({})), 1.0), 0.25);
    let trk = |t: Value| project(on(), on(), json!({"trk": t}));
    close(at(&trk(json!({"a": {"mute": true}})), 3.0), 0.25);
    close(at(&trk(json!({"b": {"solo": true}})), 3.0), 0.25);
    let audio = json!({"audio": {"v": 1, "p": {"master": {"g": -6.0205999}, "trk": {"a": {"g": -6.0205999}}}}});
    close(at(&project(on(), on(), audio), 3.0), 0.5 * 0.25 + 0.25 * 0.5);
    // The settings saved under `p1` win over the clip's own copy.
    let saved = json!({"audio": {"clips": {"a": "{\"g\":-6.0205999}"}}});
    close(
        at(&project(json!({"vMuted": "0", "vAud": "{\"g\":-20}"}), json!({}), saved), 1.0),
        0.25,
    );
}

#[test]
fn music_ducks_under_dialogue() {
    let dialogue = json!({"vMuted": "0", "vAud": "{\"role\":\"dlg\"}"});
    let music = json!({"vMuted": "0", "vAud": "{\"role\":\"mus\"}"});
    let duck = json!({"audio": {"p": {"duck": {"on": 1, "amt": 12.0}}}});
    let p = project(music, dialogue, duck);
    close(at(&p, 0.5), 0.5);
    // Under `b` the music is 12 dB down; the dialogue keeps its level.
    close(at(&p, 3.0), 0.5 * 10f64.powf(-12.0 / 20.0) + 0.25);
    // Released 0.4 s after the dialogue ends, over a 0.6 s time constant: 1 dB still to recover at 5.9 s.
    close(at(&p, 5.9), 0.5 * 10f64.powf(-12.0 * (-1.5f64 / 0.6).exp() / 20.0));
}

#[test]
fn normalising_reaches_the_target() {
    let tone: Vec<f32> = (0..6 * 48_000)
        .map(|i| (0.1 * (std::f64::consts::TAU * 997.0 * f64::from(i) / 48_000.0).sin()) as f32)
        .collect();
    let stereo = Stereo {
        left: tone.clone(),
        right: tone,
    };
    let source = Sources([(LayerId("a".into()), stereo)].into());
    let p = project(on(), on(), json!({}));
    let mix = mixdown(&p, &source, 0.0, 6.0, true).unwrap();
    assert!((mix.measure().integrated + 14.0).abs() < 0.1, "{:?}", mix.measure());
    assert!((mix.normalise_db - 6.0).abs() < 0.1);
}

#[test]
fn the_clock_follows_the_samples_played() {
    let mix = level(0.5, 2);
    let mut t = Transport::new(2.0, 25.0);
    let mut out = [1.0f32; 960];
    t.fill(&mix, &mut out);
    assert_eq!((out[0], t.time()), (0.0, 0.0));
    t.play();
    for _ in 0..100 {
        t.fill(&mix, &mut out);
    }
    assert_eq!((out[0], t.time()), (0.5, 1.0));
    for _ in 0..200 {
        t.fill(&mix, &mut out);
    }
    assert_eq!((t.state(), t.time()), (State::Paused, 2.0));
    t.play();
    assert_eq!(t.time(), 0.0);
}

/// Lets `seconds` of sound go to the device.
fn run(t: &mut Transport, seconds: f64) {
    let mut out = vec![0.0; (seconds * f64::from(mx_audio::RATE)).round() as usize * 2];
    t.fill(&Stereo::silent(0), &mut out);
}

#[test]
fn shuttling_is_heard_backwards_and_faster() {
    let ramp: Vec<f32> = (0..100).map(|i| i as f32).collect();
    let mix = Stereo {
        left: ramp.clone(),
        right: ramp,
    };
    let rate = f64::from(mx_audio::RATE);
    let mut t = Transport::new(100.0 / rate, 30.0);
    t.seek(10.0 / rate);
    t.j();
    let mut out = [0.0; 4];
    t.fill(&mix, &mut out);
    assert_eq!(out, [9.0, 9.0, 8.0, 8.0]);
    t.l();
    t.l();
    t.fill(&mix, &mut out);
    assert_eq!(out, [8.5, 8.5, 10.5, 10.5]);
}

#[test]
fn normal_playing_loops_and_shuttling_does_not() {
    let mut t = Transport::new(10.0, 30.0);
    t.set_loop(Some((2.0, 3.0)));
    t.seek(2.5);
    t.play();
    run(&mut t, 0.75);
    assert!((t.time() - 2.25).abs() < 1e-9);
    assert!((t.unlooped() - 3.25).abs() < 1e-9);
    t.l();
    run(&mut t, 0.5);
    assert!((t.time() - 3.25).abs() < 1e-9);
    t.pause();
    t.play();
    assert!((t.time() - 2.0).abs() < 1e-9);
}

#[test]
fn j_k_l_shuttle() {
    let mut t = Transport::new(10.0, 25.0);
    t.l();
    assert_eq!(t.state(), State::Playing);
    for want in [2.0, 4.0, 8.0, 8.0] {
        t.l();
        assert_eq!(t.state(), State::Shuttle(want));
    }
    run(&mut t, 0.1);
    assert!((t.time() - 0.8).abs() < 1e-9);
    t.j();
    assert_eq!(t.state(), State::Shuttle(-1.0));
    run(&mut t, 0.1);
    assert!((t.time() - 0.7).abs() < 1e-9);
    // With K held, J and L step a frame.
    t.k(true);
    assert_eq!(t.state(), State::Paused);
    t.l();
    assert!((t.time() - 0.74).abs() < 1e-9);
    t.k(false);
    t.seek(0.05);
    t.j();
    run(&mut t, 0.1);
    assert_eq!((t.state(), t.time()), (State::Paused, 0.0));
}

#[test]
fn waveform_peaks() {
    let mut channel = vec![0.0f32; 48_000];
    channel[24_000..].fill(-0.5);
    let peaks = waveform::peaks(&channel, 48_000.0);
    assert_eq!(peaks.len(), 50);
    assert_eq!((peaks[0], peaks[49]), (0.0, 0.5));
    assert!(waveform::peaks(&[], 48_000.0).is_empty());
}
