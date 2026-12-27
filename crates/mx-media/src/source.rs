//! The media of a project, as the renderer asks for it.

use crate::{command, decode_audio, probe, Decoder, Info, Tools, Video};
use mx_audio::mix::AudioSource;
use mx_audio::Stereo;
use mx_model::{LayerId, Project};
use mx_render::media::{MediaSource, Stills};
use mx_render::Frame;
use serde_json::Value;
use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

/// Decoded pictures kept for scrubbing back and forth.
const CACHE_BYTES: usize = 512 * 1024 * 1024;

/// A file written out of the project, removed when dropped.
struct TempFile(PathBuf);

impl TempFile {
    fn new(bytes: &[u8]) -> Result<Self, String> {
        use std::io::Write;
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let name = format!(
            "mooxel-{}-{stamp}-{}.media",
            std::process::id(),
            COUNT.fetch_add(1, Ordering::Relaxed)
        );
        let path = std::env::temp_dir().join(name);
        // `create_new`: never write through a file or link that is already there.
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|e| e.to_string())?;
        let temp = Self(path);
        file.write_all(bytes).map_err(|e| e.to_string())?;
        Ok(temp)
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

struct Open {
    // Declared first, so the process ends before its file is removed (Windows needs this).
    decoder: Option<Mutex<Decoder>>,
    info: Info,
    /// Decoded on first use.
    audio: OnceLock<Result<Stereo, String>>,
    /// The small copy the decoder reads instead of `file`.
    proxy: Option<TempFile>,
    file: TempFile,
    tools: Tools,
}

type Key = (usize, usize);

/// Least recently used first.
#[derive(Default)]
struct Cache {
    frames: VecDeque<(Key, Vec<u8>)>,
    bytes: usize,
}

impl Cache {
    fn get(&mut self, key: Key) -> Option<Vec<u8>> {
        let at = self.frames.iter().position(|f| f.0 == key)?;
        let entry = self.frames.remove(at)?;
        let pixels = entry.1.clone();
        self.frames.push_back(entry);
        Some(pixels)
    }

    fn put(&mut self, key: Key, pixels: &[u8]) {
        if pixels.len() > CACHE_BYTES {
            return;
        }
        while self.bytes + pixels.len() > CACHE_BYTES {
            let Some(old) = self.frames.pop_front() else { break };
            self.bytes -= old.1.len();
        }
        self.bytes += pixels.len();
        self.frames.push_back((key, pixels.to_vec()));
    }
}

pub struct Media {
    stills: Stills,
    files: Vec<Open>,
    layers: BTreeMap<LayerId, usize>,
    cache: Mutex<Cache>,
    /// Clips whose file could not be opened, with the reason. They render as missing.
    pub problems: Vec<(LayerId, String)>,
}

impl Media {
    /// Opens the video and audio files embedded in the project. Layers that share an asset share its decoder.
    pub fn new(tools: &Tools, project: &Project) -> Result<Self, String> {
        Self::open(tools, project, None)
    }

    /// Like [`Media::new`], but video taller than `height` is first copied to a smaller file that is quick to
    /// decode and to seek in, for preview. This takes a while. Video with transparency is used as it is.
    pub fn with_proxies(tools: &Tools, project: &Project, height: u32) -> Result<Self, String> {
        Self::open(tools, project, Some(height.max(16)))
    }

    /// How many files are read through a proxy.
    pub fn proxies(&self) -> usize {
        self.files.iter().filter(|f| f.proxy.is_some()).count()
    }

    fn open(tools: &Tools, project: &Project, proxy: Option<u32>) -> Result<Self, String> {
        let assets = project.assets().map_err(|e| e.to_string())?;
        let mut out = Self {
            stills: Stills::new(project)?,
            files: Vec::new(),
            layers: BTreeMap::new(),
            cache: Mutex::default(),
            problems: Vec::new(),
        };
        let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
        for layer in &project.layers {
            let Some(media) = layer.extra.get("media").filter(|m| m["kind"] == "video" || m["kind"] == "audio") else {
                continue;
            };
            let asset = media["data"]["assetId"]
                .as_str()
                .or_else(|| layer.extra.get("data").and_then(|d| d.get("assetId")).and_then(Value::as_str));
            let url = asset
                .and_then(|id| assets.iter().find(|a| a.id == id))
                .map(|a| a.data.as_str())
                .or_else(|| media["src"].as_str());
            let Some(url) = url else {
                out.problems
                    .push((layer.id.clone(), "the project holds no file for this clip".into()));
                continue;
            };
            if let Some(&at) = seen.get(url) {
                out.layers.insert(layer.id.clone(), at);
                continue;
            }
            match open(tools, url) {
                Ok(mut file) => {
                    if let Some(height) = proxy {
                        // Without a proxy the clip still plays from the original.
                        if let Err(e) = add_proxy(&mut file, height) {
                            out.problems.push((layer.id.clone(), format!("no proxy: {e}")));
                        }
                    }
                    seen.insert(url, out.files.len());
                    out.layers.insert(layer.id.clone(), out.files.len());
                    out.files.push(file);
                }
                Err(e) => out.problems.push((layer.id.clone(), e)),
            }
        }
        Ok(out)
    }

    pub fn info(&self, layer: &LayerId) -> Option<&Info> {
        self.layers.get(layer).map(|&i| &self.files[i].info)
    }
}

fn open(tools: &Tools, url: &str) -> Result<Open, String> {
    let (head, body) = url.split_once(',').ok_or("the file is not embedded in the project")?;
    if !head.starts_with("data:") || !head.ends_with(";base64") {
        return Err("the file is not embedded in the project".into());
    }
    let file = TempFile::new(&mx_color::project::base64(body)?)?;
    let info = probe(tools, &file.0)?;
    let decoder = info.video.clone().map(|v| Mutex::new(Decoder::new(tools, &file.0, v)));
    Ok(Open {
        decoder,
        info,
        audio: OnceLock::new(),
        proxy: None,
        file,
        tools: tools.clone(),
    })
}

/// Motion JPEG: every frame stands alone, and every FFmpeg build can write it.
fn add_proxy(open: &mut Open, height: u32) -> Result<(), String> {
    let Some(video) = open.info.video.as_ref().filter(|v| v.height > height && !v.alpha) else {
        return Ok(());
    };
    let file = TempFile::new(&[])?;
    encode_proxy(&open.tools, &open.file.0, &file.0, video, height)?;
    let mut small = probe(&open.tools, &file.0)?.video.ok_or("the proxy has no video")?;
    if small.times.len() != video.times.len() {
        return Err("the proxy's frames do not match the original's".into());
    }
    small.matrix = "bt601";
    open.decoder = Some(Mutex::new(Decoder::new(&open.tools, &file.0, small)));
    open.proxy = Some(file);
    Ok(())
}

fn encode_proxy(tools: &Tools, from: &Path, to: &Path, video: &Video, height: u32) -> Result<(), String> {
    let even = |v: u64| (v / 2).max(1) * 2;
    let h = even(u64::from(height));
    let w = even(u64::from(video.width) * h / u64::from(video.height));
    // Frame `n` is stamped n/30 s, so none are merged or repeated whatever the original's timing.
    let filter = format!(
        "scale={w}:{h}:in_color_matrix={}:flags=bilinear+accurate_rnd+full_chroma_int,format=rgb24,\
         scale=out_color_matrix=bt601:out_range=full,format=yuvj420p,setsar=1,settb=1/30,setpts=N",
        video.matrix
    );
    let status = command(&tools.ffmpeg)
        .args(["-v", "quiet", "-nostdin", "-y", "-protocol_whitelist", "file", "-i"])
        .arg(from)
        .args(["-map", "0:V:0", "-an", "-sn", "-dn", "-vf", &filter, "-fps_mode", "passthrough"])
        .args(["-enc_time_base", "1:30", "-c:v", "mjpeg", "-q:v", "3", "-f", "mov"])
        .arg(to)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| format!("ffmpeg did not start: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err("ffmpeg could not make the proxy".into())
    }
}

impl MediaSource for Media {
    fn frame(&self, layer: &LayerId, seconds: f64) -> Result<Option<Frame>, String> {
        let Some(&at) = self.layers.get(layer) else {
            return self.stills.frame(layer, seconds);
        };
        let Some(decoder) = &self.files[at].decoder else {
            return Ok(None);
        };
        let mut decoder = decoder.lock().map_err(|_| "a decoder failed earlier")?;
        // The frame is chosen by the original's timing, which a proxy does not keep.
        let original = self.files[at].info.video.as_ref().ok_or("the file has no video")?;
        let index = original.index(seconds);
        let (width, height) = (decoder.video().width, decoder.video().height);
        let mut cache = self.cache.lock().map_err(|_| "the frame cache failed earlier")?;
        let rgba = match cache.get((at, index)) {
            Some(pixels) => pixels,
            None => {
                let pixels = decoder.frame(index)?;
                cache.put((at, index), &pixels);
                pixels
            }
        };
        Ok(Some(Frame { width, height, rgba }))
    }

    fn natural_size(&self, layer: &LayerId) -> Option<(u32, u32)> {
        match self.layers.get(layer) {
            Some(&at) => self.files[at].info.video.as_ref().map(|v| (v.width, v.height)),
            None => self.stills.natural_size(layer),
        }
    }

    fn duration(&self, layer: &LayerId) -> Option<f64> {
        self.info(layer).map(|i| i.duration)
    }
}

impl AudioSource for Media {
    fn audio(&self, layer: &LayerId) -> Result<Option<&Stereo>, String> {
        let Some(open) = self.layers.get(layer).map(|&i| &self.files[i]) else {
            return Ok(None);
        };
        if !open.info.has_audio {
            return Ok(None);
        }
        let decoded = open
            .audio
            .get_or_init(|| decode_audio(&open.tools, &open.file.0).map(|s| Stereo::from_interleaved(&s)));
        decoded.as_ref().map(Some).map_err(Clone::clone)
    }
}
