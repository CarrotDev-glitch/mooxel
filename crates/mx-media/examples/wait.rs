//! How long playback waits for decoded frames when each one is followed by 30 ms of other work.
//!
//!     cargo run --release -p mx-media --example wait -- video.mp4

use mx_media::{probe, Decoder, Tools};
use std::time::{Duration, Instant};

fn main() -> Result<(), String> {
    let path = std::env::args().nth(1).ok_or("give a video file")?;
    let path = std::path::Path::new(&path);
    let tools = Tools::find()?;
    let video = probe(&tools, path)?.video.ok_or("the file has no video")?;
    let count = video.times.len().min(90);
    let mut decoder = Decoder::new(&tools, path, video);
    decoder.frame(0)?;
    let mut waited = Duration::ZERO;
    for i in 1..count {
        std::thread::sleep(Duration::from_millis(30));
        let start = Instant::now();
        decoder.frame(i)?;
        waited += start.elapsed();
    }
    println!("waited {:.1} ms a frame", waited.as_secs_f64() * 1000.0 / (count - 1) as f64);
    Ok(())
}
