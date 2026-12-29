use mx_audio::clock::{State, Transport};
use mx_audio::{Stereo, RATE};
use mx_output::Feed;
use std::sync::Arc;

/// Left counts up one step a sample, right is its negative.
fn ramp(len: usize) -> Arc<Stereo> {
    let left: Vec<f32> = (0..len).map(|i| i as f32 / 100_000.0).collect();
    let right = left.iter().map(|v| -v).collect();
    Arc::new(Stereo { left, right })
}

fn playing(rate: u32, channels: u16) -> Feed {
    let mut feed = Feed::new(Transport::new(1.0, 30.0), ramp(RATE as usize), rate, channels);
    feed.control(Transport::play);
    feed
}

#[test]
fn at_the_project_rate_samples_pass_unchanged_across_buffers() {
    let mut feed = playing(RATE, 2);
    let mut out = [0.0; 200];
    let mut index = 0;
    for _ in 0..5 {
        feed.fill(&mut out, 0.0);
        for pair in out.chunks(2) {
            assert_eq!(pair, [index as f32 / 100_000.0, -(index as f32) / 100_000.0]);
            index += 1;
        }
    }
}

#[test]
fn another_device_rate_plays_at_the_same_speed_without_seams() {
    let mut feed = playing(44_100, 2);
    let mut out = vec![0.0; 882 * 2];
    let mut frame = 0;
    for _ in 0..10 {
        feed.fill(&mut out, 0.0);
        for pair in out.chunks(2) {
            let source = f64::from(frame) * f64::from(RATE) / 44_100.0;
            assert!((f64::from(pair[0]) * 100_000.0 - source).abs() < 0.01, "{frame}");
            frame += 1;
        }
    }
    // Ten buffers of 20 ms are 200 ms.
    assert!((feed.heard(1.0) - 0.2).abs() < 1e-3);
}

#[test]
fn channels_are_folded_or_left_silent() {
    let mix = Arc::new(Stereo {
        left: vec![0.5; 100],
        right: vec![0.1; 100],
    });
    for (channels, want) in [(1, vec![0.3]), (6, vec![0.5, 0.1, 0.0, 0.0, 0.0, 0.0])] {
        let mut feed = Feed::new(Transport::new(1.0, 30.0), mix.clone(), RATE, channels);
        feed.control(Transport::play);
        let mut out = vec![1.0; want.len() * 2];
        feed.fill(&mut out, 0.0);
        for (got, want) in out.iter().zip(want.iter().cycle()) {
            assert!((got - want).abs() < 1e-6, "{out:?}");
        }
    }
}

#[test]
fn the_heard_time_trails_by_the_latency_and_never_goes_before_the_start() {
    let mut feed = playing(RATE, 2);
    let mut buffer = vec![0.0; 480 * 2];
    // The first buffer is not heard yet.
    feed.fill(&mut buffer, 0.03);
    assert_eq!(feed.heard(0.0), 0.0);
    for _ in 0..9 {
        feed.fill(&mut buffer, 0.03);
    }
    // The tenth buffer began at 90 ms; its first sample is heard 30 ms after the callback.
    assert!((feed.heard(0.0) - 0.06).abs() < 1e-4, "{}", feed.heard(0.0));
    assert!((feed.heard(0.005) - 0.065).abs() < 1e-4);
    // It never passes what has been handed to the device.
    assert!((feed.heard(5.0) - 0.1).abs() < 1e-4);
    feed.control(|t| t.seek(0.5));
    assert_eq!(feed.heard(0.0), 0.5);
}

#[test]
fn pausing_is_silent_and_a_seek_drops_what_was_buffered() {
    let mut feed = playing(44_100, 2);
    let mut out = [0.0; 64];
    feed.fill(&mut out, 0.0);
    feed.control(Transport::pause);
    feed.fill(&mut out, 0.0);
    assert_eq!(out, [0.0; 64]);
    feed.control(|t| t.seek(0.5));
    feed.control(Transport::play);
    feed.fill(&mut out, 0.0);
    assert_eq!(out[0], 24_000.0 / 100_000.0);
}

#[test]
fn playback_stops_at_the_end() {
    let mut feed = playing(RATE, 2);
    feed.control(|t| t.seek(0.999));
    let mut out = vec![1.0; 960];
    feed.fill(&mut out, 0.0);
    assert_eq!(feed.state(), State::Paused);
    // 48 samples were left; the rest is silence.
    assert_ne!(out[2 * 47], 0.0);
    assert_eq!(&out[2 * 48..], &[0.0; 960 - 96]);
    assert_eq!(feed.heard(0.0), 1.0);
}

#[test]
fn the_time_heard_goes_round_with_the_loop() {
    let mut t = Transport::new(10.0, 30.0);
    t.set_loop(Some((1.0, 2.0)));
    t.seek(1.9);
    t.play();
    let mut feed = Feed::new(t, Arc::new(Stereo::silent(0)), 48_000, 2);
    let mut out = vec![0.0; 9_600 * 2];
    feed.fill(&mut out, 0.0);
    assert!((feed.heard(0.05) - 1.95).abs() < 1e-3);
    assert!((feed.heard(0.15) - 1.05).abs() < 1e-3);
}

#[test]
fn the_time_heard_stays_on_the_timeline_after_looping() {
    let mut t = Transport::new(10.0, 30.0);
    t.set_loop(Some((0.0, 10.0)));
    t.seek(9.9);
    t.play();
    let mut feed = Feed::new(t, Arc::new(Stereo::silent(0)), 48_000, 2);
    let mut out = vec![0.0; 9_600 * 2];
    // Once round the loop.
    feed.fill(&mut out, 0.0);
    // Seeking while still looping, then turning the loop off.
    feed.control(|t| t.seek(4.0));
    feed.fill(&mut out, 0.0);
    assert!((feed.heard(0.1) - 4.1).abs() < 1e-3, "{}", feed.heard(0.1));
    feed.control(|t| t.set_loop(None));
    feed.fill(&mut out, 0.0);
    assert!((feed.heard(0.1) - 4.3).abs() < 1e-3, "{}", feed.heard(0.1));
}
