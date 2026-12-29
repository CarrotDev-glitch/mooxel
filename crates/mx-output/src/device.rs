//! The default output device, through cpal (WASAPI, shared mode).

use crate::Feed;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample, StreamConfig};
use mx_audio::clock::{State, Transport};
use mx_audio::Stereo;
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex, MutexGuard, Once, PoisonError};
use std::time::Instant;

struct Shared {
    feed: Feed,
    /// When the device last asked for samples.
    asked: Instant,
    error: Option<String>,
}

fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    // A panic elsewhere must not silence the sound.
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct Player {
    shared: Arc<Mutex<Shared>>,
    _stream: cpal::Stream,
    /// The name of the device opened.
    name: Option<String>,
}

/// cpal keeps one device enumerator for the whole process, but closes COM on the thread that made it when that
/// thread ends, and the next use then crashes. So make it on a thread that never ends, before anything else does.
fn keep_com_open() {
    static STARTED: Once = Once::new();
    STARTED.call_once(|| {
        let (ready, made) = channel();
        std::thread::spawn(move || {
            let _ = cpal::default_host().default_output_device();
            let _ = ready.send(());
            loop {
                std::thread::park();
            }
        });
        let _ = made.recv();
    });
}

fn default_name() -> Option<String> {
    keep_com_open();
    cpal::default_host().default_output_device()?.name().ok()
}

fn stream<T: SizedSample + FromSample<f32>>(
    device: &cpal::Device,
    config: &StreamConfig,
    shared: Arc<Mutex<Shared>>,
) -> Result<cpal::Stream, cpal::BuildStreamError> {
    let errors = shared.clone();
    let mut samples = Vec::new();
    device.build_output_stream(
        config,
        move |out: &mut [T], info: &cpal::OutputCallbackInfo| {
            let time = info.timestamp();
            let latency = time.playback.duration_since(&time.callback).map_or(0.0, |d| d.as_secs_f64());
            samples.resize(out.len(), 0.0);
            let mut shared = lock(&shared);
            shared.asked = Instant::now();
            shared.feed.fill(&mut samples, latency);
            for (to, from) in out.iter_mut().zip(&samples) {
                *to = T::from_sample(*from);
            }
        },
        move |e| lock(&errors).error = Some(e.to_string()),
        None,
    )
}

impl Player {
    /// Opens the default output device. Fails if there is none.
    pub fn open(transport: Transport, mix: Arc<Stereo>) -> Result<Self, String> {
        keep_com_open();
        let device = cpal::default_host().default_output_device().ok_or("no sound output device")?;
        let supported = device.default_output_config().map_err(|e| e.to_string())?;
        let config = supported.config();
        let shared = Arc::new(Mutex::new(Shared {
            feed: Feed::new(transport, mix, config.sample_rate.0, config.channels),
            asked: Instant::now(),
            error: None,
        }));
        let s = shared.clone();
        let stream = match supported.sample_format() {
            SampleFormat::F32 => stream::<f32>(&device, &config, s),
            SampleFormat::I16 => stream::<i16>(&device, &config, s),
            SampleFormat::I32 => stream::<i32>(&device, &config, s),
            SampleFormat::U16 => stream::<u16>(&device, &config, s),
            other => return Err(format!("unsupported device sample format: {other}")),
        }
        .map_err(|e| e.to_string())?;
        // The stream runs all the time and is silent unless playing, so starting takes one buffer.
        stream.play().map_err(|e| e.to_string())?;
        Ok(Self {
            shared,
            _stream: stream,
            name: device.name().ok(),
        })
    }

    /// Whether the default output device is now another one. The stream stays on the one it was opened on, so open a
    /// new player then. Devices are told apart by name.
    pub fn moved(&self) -> bool {
        default_name().is_some_and(|now| Some(now) != self.name)
    }

    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// Whether there is a default device to open.
    pub fn available() -> bool {
        default_name().is_some()
    }

    /// The transport as it is now, to carry over to a new player.
    pub fn transport(&self) -> Transport {
        lock(&self.shared).feed.transport().clone()
    }

    /// Seeks, plays, pauses or shuttles.
    pub fn control<R>(&self, f: impl FnOnce(&mut Transport) -> R) -> R {
        lock(&self.shared).feed.control(f)
    }

    pub fn set_mix(&self, mix: Arc<Stereo>) {
        lock(&self.shared).feed.set_mix(mix);
    }

    pub fn state(&self) -> State {
        lock(&self.shared).feed.state()
    }

    /// The moment being heard, which the picture should show.
    pub fn time(&self) -> f64 {
        let shared = lock(&self.shared);
        shared.feed.heard(shared.asked.elapsed().as_secs_f64())
    }

    /// Advances a silent shuttle by `elapsed` seconds.
    pub fn tick(&self, elapsed: f64) {
        lock(&self.shared).feed.tick(elapsed);
    }

    /// Why the device stopped, if it did. Open a new player then.
    pub fn error(&self) -> Option<String> {
        lock(&self.shared).error.clone()
    }
}
