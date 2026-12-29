//! Decoding processes for one open file. A process is read forwards while the wanted frames are close ahead, a few
//! frames in advance, so decoding happens while the last frame is being drawn. A few processes are kept, so two clips cut from one file do not restart each other on every frame.

use crate::{command, Tools, Video};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::mpsc::{sync_channel, Receiver, RecvTimeoutError, TryRecvError};
use std::time::{Duration, Instant};

/// A process still seeking is kept for requests this far ahead, so that playing on does not restart it every frame.
const WAIT_AHEAD: usize = 240;
/// Further ahead than this, seeking is used instead of reading every frame in between.
const READ_AHEAD: usize = 48;
const MAX_RUNS: usize = 3;
/// How long [`Decoder::try_frame`] waits for a frame that is nearly there, so that ordinary jitter is not lateness.
const PATIENCE: Duration = Duration::from_millis(8);
/// A process that is still seeking is not replaced while it has been asked about this recently.
const IN_USE: Duration = Duration::from_millis(200);
/// Memory for the frames one process decodes ahead: eight at 1080p, one at least.
const AHEAD_BYTES: usize = 64 * 1024 * 1024;

struct Run {
    child: Child,
    /// Filled by a thread that reads the process. It ends when the process does, or when this is dropped.
    frames: Receiver<std::io::Result<Vec<u8>>>,
    /// The index of the frame the next read returns.
    next: usize,
    /// Whether any frame has arrived. Until then the process is still seeking.
    started: bool,
    /// When a frame was last asked of it.
    asked: Instant,
}

impl Drop for Run {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub struct Decoder {
    tools: Tools,
    path: PathBuf,
    video: Video,
    /// Least recently used first.
    runs: Vec<Run>,
    starts: usize,
}

impl Decoder {
    pub fn new(tools: &Tools, path: &Path, video: Video) -> Self {
        Self {
            tools: tools.clone(),
            path: path.into(),
            video,
            runs: Vec::new(),
            starts: 0,
        }
    }

    pub fn video(&self) -> &Video {
        &self.video
    }

    /// How many processes have been started.
    pub fn starts(&self) -> usize {
        self.starts
    }

    /// Frame `index` as RGBA with straight alpha. Waits for it.
    pub fn frame(&mut self, index: usize) -> Result<Vec<u8>, String> {
        match self.read(index, true)? {
            Some((_, pixels)) => Ok(pixels),
            None => Err(format!("ffmpeg gave no frame {index}")),
        }
    }

    /// Like [`Decoder::frame`] but waits a few milliseconds at most. Returns the newest frame up to `index` that has arrived since the
    /// last call, with its number, which is below `index` while the process is behind. `None` if nothing has arrived.
    pub fn try_frame(&mut self, index: usize) -> Result<Option<(usize, Vec<u8>)>, String> {
        self.read(index, false)
    }

    fn read(&mut self, index: usize, wait: bool) -> Result<Option<(usize, Vec<u8>)>, String> {
        let index = index.min(self.video.times.len() - 1);
        let reachable = self.runs.iter().position(|r| {
            let ahead = if r.started { READ_AHEAD } else { WAIT_AHEAD };
            index >= r.next && index - r.next < ahead
        });
        let mut run = match reachable {
            Some(at) => self.runs.remove(at),
            None => {
                if self.runs.len() >= MAX_RUNS {
                    // Without waiting, a process that is still seeking must be left to arrive, or clips that read
                    // many places of one file would keep replacing each other's and none would ever get a frame.
                    let spare = self.runs.iter().position(|r| wait || r.started || r.asked.elapsed() > IN_USE);
                    match spare {
                        Some(at) => drop(self.runs.remove(at)),
                        None => return Ok(None),
                    }
                }
                self.start(index)?
            }
        };
        run.asked = Instant::now();
        let deadline = run.asked + PATIENCE;
        let mut newest = None;
        while run.next <= index {
            let received = if wait {
                run.frames.recv().map_err(|_| TryRecvError::Disconnected)
            } else {
                run.frames
                    .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                    .map_err(|e| match e {
                        RecvTimeoutError::Timeout => TryRecvError::Empty,
                        RecvTimeoutError::Disconnected => TryRecvError::Disconnected,
                    })
            };
            // A run that fails is dropped here, which ends its process.
            let pixels = match received {
                Ok(Ok(pixels)) => pixels,
                Ok(Err(e)) => return Err(format!("ffmpeg stopped before frame {index}: {e}")),
                Err(TryRecvError::Disconnected) => return Err(format!("ffmpeg stopped before frame {index}")),
                Err(TryRecvError::Empty) => break,
            };
            newest = Some((run.next, pixels));
            run.next += 1;
            run.started = true;
        }
        self.runs.push(run);
        Ok(newest)
    }

    fn start(&mut self, index: usize) -> Result<Run, String> {
        let v = &self.video;
        let mut c = command(&self.tools.ffmpeg);
        c.args(["-v", "quiet", "-nostdin", "-protocol_whitelist", "file"]);
        // For example `auto` or `d3d11va`. FFmpeg decodes in software if the hardware cannot.
        if let Some(kind) = std::env::var_os("MOOXEL_HWACCEL").filter(|k| !k.is_empty()) {
            c.arg("-hwaccel").arg(kind);
        }
        if let Some(decoder) = v.decoder {
            c.args(["-c:v", decoder]);
        }
        if index > 0 {
            // Half a frame early: frames before this time are dropped, so the first one out is `index`.
            let at = (v.times[index - 1] + v.times[index]) / 2.0;
            c.arg("-ss").arg(format!("{at:.6}"));
        }
        c.arg("-i").arg(&self.path);
        let filter = format!(
            "scale={}:{}:in_color_matrix={}:flags=bilinear+accurate_rnd+full_chroma_int,format=rgba",
            v.width, v.height, v.matrix
        );
        c.args(["-map", "0:V:0", "-an", "-sn", "-dn", "-vf", &filter]);
        c.args(["-fps_mode", "passthrough", "-f", "rawvideo", "pipe:1"]);
        let mut child = c
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("ffmpeg did not start: {e}"))?;
        let mut out = child.stdout.take().ok_or("ffmpeg has no output")?;
        let size = v.width as usize * v.height as usize * 4;
        // One more frame is held by the thread while the channel is full.
        let (send, frames) = sync_channel((AHEAD_BYTES / size).saturating_sub(1));
        let run = Run {
            child,
            frames,
            next: index,
            started: false,
            asked: Instant::now(),
        };
        std::thread::Builder::new()
            .name("mx-decode".into())
            .spawn(move || loop {
                let mut pixels = vec![0; size];
                let read = out.read_exact(&mut pixels).map(|()| pixels);
                let failed = read.is_err();
                if send.send(read).is_err() || failed {
                    break;
                }
            })
            .map_err(|e| e.to_string())?;
        self.starts += 1;
        Ok(run)
    }
}
