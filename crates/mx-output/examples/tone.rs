//! Plays two seconds of a 440 Hz tone through the default output device and prints the playback clock.
//!
//!     cargo run --release -p mx-output --example tone

use mx_audio::clock::{State, Transport};
use mx_audio::{Stereo, RATE};
use mx_output::Player;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn main() -> Result<(), String> {
    let wave: Vec<f32> = (0..2 * RATE)
        .map(|i| (f64::from(i) * 440.0 * std::f64::consts::TAU / f64::from(RATE)).sin() as f32 * 0.2)
        .collect();
    let mix = Arc::new(Stereo {
        left: wave.clone(),
        right: wave,
    });
    let player = Player::open(Transport::new(2.0, 30.0), mix)?;
    // A device that has only just opened may drop the first moments, so give it time, as an app that opens it at
    // start-up does.
    std::thread::sleep(Duration::from_millis(1000));
    player.control(Transport::play);
    let start = Instant::now();
    while player.state() == State::Playing && start.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(250));
        println!("wall {:.3} s, heard {:.3} s", start.elapsed().as_secs_f64(), player.time());
        if let Some(e) = player.error() {
            return Err(e);
        }
    }
    // Let the device play what it still holds.
    std::thread::sleep(Duration::from_millis(300));
    Ok(())
}
