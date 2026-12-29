//! The media of a project, as the renderer asks for it.

use crate::{decode_audio, probe, proxy, Decoder, Info, Tools, Video};
use mx_audio::mix::AudioSource;
use mx_audio::Stereo;
use mx_model::{LayerId, Project};
use mx_render::media::{source_of, MediaSource, Stills};
use mx_render::Frame;
use serde_json::Value;
use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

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

struct Source {
    decoder: Decoder,
    /// Whether it reads a proxy.
    proxy: bool,
}

struct Open {
    // Declared first, so the process ends before its file is removed (Windows needs this).
    source: Option<Mutex<Source>>,
    info: Info,
    /// Decoded on first use.
    audio: OnceLock<Result<Stereo, String>>,
    /// Set if the file is to be read through a proxy.
    want: Option<Wanted>,
    /// A proxy that is not kept, because there is no cache folder.
    scratch: Option<TempFile>,
    file: TempFile,
    tools: Tools,
}

struct Wanted {
    height: u32,
    /// Where it is kept. `None` without a cache folder.
    path: Option<PathBuf>,
}

impl Open {
    /// Reads from the proxy at `path` from now on.
    fn use_proxy(&self, path: &std::path::Path, video: Video) {
        if let Some(source) = &self.source {
            let mut source = source.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            *source = Source {
                decoder: Decoder::new(&self.tools, path, video),
                proxy: true,
            };
        }
    }

    /// Makes the missing proxy and switches to it.
    fn make_proxy(&self, stop: &AtomicBool) -> Result<(), String> {
        let (Some(want), Some(video)) = (&self.want, &self.info.video) else {
            return Ok(());
        };
        let scratch;
        let path = match (&want.path, &self.scratch) {
            (Some(path), _) => path,
            (None, Some(file)) => {
                scratch = file.0.with_extension("mov");
                &scratch
            }
            (None, None) => return Err("there is nowhere to put the proxy".into()),
        };
        let small = proxy::make(&self.tools, &self.file.0, path, video, want.height, stop)?;
        self.use_proxy(path, small);
        Ok(())
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        // The process goes first, then the unkept proxy it was reading.
        self.source = None;
        if let Some(file) = &self.scratch {
            let _ = std::fs::remove_file(file.0.with_extension("mov"));
        }
    }
}

/// Which file, whether from the proxy, and the frame number.
type Key = (usize, bool, usize);

/// Least recently used first.
#[derive(Default)]
struct Cache {
    frames: VecDeque<(Key, Vec<u8>)>,
    bytes: usize,
}

impl Cache {
    fn has(&self, key: Key) -> bool {
        self.frames.iter().any(|f| f.0 == key)
    }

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
    /// Stops and joins the proxy thread.
    making: Option<JoinHandle<()>>,
    stop: Arc<AtomicBool>,
    pending: Arc<AtomicUsize>,
    failed: Arc<Mutex<Vec<String>>>,
    /// Never wait for a picture, see [`Media::set_live`].
    live: bool,
    /// The picture each layer showed last.
    shown: Mutex<BTreeMap<LayerId, Key>>,
    stale: AtomicBool,
    /// Nanoseconds spent getting pictures since [`Media::take_wait`].
    waited: AtomicU64,
    files: Vec<Arc<Open>>,
    layers: BTreeMap<LayerId, usize>,
    /// The file of each asset or source.
    sources: BTreeMap<String, usize>,
    cache: Mutex<Cache>,
    /// Clips whose file could not be opened, with the reason. They render as missing.
    pub problems: Vec<(LayerId, String)>,
}

impl Media {
    /// Opens the video and audio files embedded in the project. Layers that share an asset share its decoder.
    pub fn new(tools: &Tools, project: &Project) -> Result<Self, String> {
        Self::open(tools, project, None)
    }

    /// Like [`Media::new`], but video taller than `height` is read from a smaller copy that is quick to decode and
    /// to seek in, for preview. Copies are kept between runs. Making a missing one takes a while, and this waits for
    /// it. Video with transparency is used as it is.
    pub fn with_proxies(tools: &Tools, project: &Project, height: u32) -> Result<Self, String> {
        let mut out = Self::open(tools, project, Some(height.max(16)))?;
        let never = AtomicBool::new(false);
        let mut problems = Vec::new();
        for (at, open) in out.files.iter().enumerate() {
            if open.needs_proxy() {
                // Without a proxy the clip still plays from the original.
                if let Err(e) = open.make_proxy(&never) {
                    let layer = out.layers.iter().find(|l| *l.1 == at).map(|l| l.0.clone());
                    problems.extend(layer.map(|id| (id, format!("no proxy: {e}"))));
                }
            }
        }
        out.problems.extend(problems);
        out.trim();
        Ok(out)
    }

    /// Like [`Media::with_proxies`], but returns at once. Missing copies are made one after another in the
    /// background, and each file plays from the original until its copy is ready.
    pub fn with_background_proxies(tools: &Tools, project: &Project, height: u32) -> Result<Self, String> {
        let mut out = Self::open(tools, project, Some(height.max(16)))?;
        out.trim();
        let missing: Vec<_> = out.files.iter().filter(|f| f.needs_proxy()).cloned().collect();
        if missing.is_empty() {
            return Ok(out);
        }
        out.pending.store(missing.len(), Ordering::SeqCst);
        let (stop, pending, failed) = (out.stop.clone(), out.pending.clone(), out.failed.clone());
        let thread = std::thread::Builder::new().name("mx-proxy".into()).spawn(move || {
            for open in missing {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                if let Err(e) = open.make_proxy(&stop) {
                    failed.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(e);
                }
                pending.fetch_sub(1, Ordering::SeqCst);
            }
        });
        out.making = Some(thread.map_err(|e| e.to_string())?);
        Ok(out)
    }

    fn trim(&self) {
        if let Some(folder) = proxy::folder() {
            let used: Vec<_> = self.files.iter().filter_map(|f| f.want.as_ref()?.path.clone()).collect();
            proxy::trim(&folder, &used);
        }
    }

    /// How many files are read through a proxy.
    pub fn proxies(&self) -> usize {
        let proxied = |f: &&Arc<Open>| f.source.as_ref().is_some_and(|s| s.lock().is_ok_and(|s| s.proxy));
        self.files.iter().filter(proxied).count()
    }

    /// How many proxies are still to be made in the background.
    pub fn proxies_pending(&self) -> usize {
        self.pending.load(Ordering::SeqCst)
    }

    /// Why background proxies could not be made, each reported once.
    pub fn take_proxy_errors(&self) -> Vec<String> {
        std::mem::take(&mut *self.failed.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
    }

    /// For playback in a window. A layer that has already shown a picture is not waited for: while its new one is
    /// being decoded it gets the old one, and [`Media::take_stale`] says so. Leave this off to export or compare.
    pub fn set_live(&mut self, live: bool) {
        self.live = live;
    }

    /// Whether, since the last call, any picture handed out was older than the one asked for.
    pub fn take_stale(&self) -> bool {
        self.stale.swap(false, Ordering::SeqCst)
    }

    /// The time spent getting video pictures since the last call.
    pub fn take_wait(&self) -> Duration {
        Duration::from_nanos(self.waited.swap(0, Ordering::SeqCst))
    }

    fn open(tools: &Tools, project: &Project, proxy: Option<u32>) -> Result<Self, String> {
        let assets = project.assets().map_err(|e| e.to_string())?;
        let mut out = Self {
            stills: Stills::new(project)?,
            making: None,
            stop: Arc::default(),
            pending: Arc::default(),
            failed: Arc::default(),
            live: false,
            shown: Mutex::default(),
            stale: AtomicBool::new(false),
            waited: AtomicU64::new(0),
            files: Vec::new(),
            layers: BTreeMap::new(),
            sources: BTreeMap::new(),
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
                out.sources.extend(source_of(layer).map(|s| (s.to_string(), at)));
                continue;
            }
            match open(tools, url, proxy) {
                Ok(file) => {
                    seen.insert(url, out.files.len());
                    out.sources.extend(source_of(layer).map(|s| (s.to_string(), out.files.len())));
                    out.layers.insert(layer.id.clone(), out.files.len());
                    out.files.push(Arc::new(file));
                }
                Err(e) => out.problems.push((layer.id.clone(), e)),
            }
        }
        Ok(out)
    }

    /// Follow an edit that added layers, or gave an id to another file's clip. No file is opened.
    pub fn adopt(&mut self, project: &Project) {
        self.stills.adopt(project);
        let playable = project
            .layers
            .iter()
            .filter(|l| l.extra.get("media").is_some_and(|m| m["kind"] == "video" || m["kind"] == "audio"));
        self.layers = playable
            .filter_map(|l| Some((l.id.clone(), *self.sources.get(source_of(l)?)?)))
            .collect();
    }

    pub fn info(&self, layer: &LayerId) -> Option<&Info> {
        self.layers.get(layer).map(|&i| &self.files[i].info)
    }
}

fn open(tools: &Tools, url: &str, proxy_height: Option<u32>) -> Result<Open, String> {
    let (head, body) = url.split_once(',').ok_or("the file is not embedded in the project")?;
    if !head.starts_with("data:") || !head.ends_with(";base64") {
        return Err("the file is not embedded in the project".into());
    }
    let bytes = mx_color::project::base64(body)?;
    let file = TempFile::new(&bytes)?;
    let info = probe(tools, &file.0)?;
    let large = |height: u32| info.video.as_ref().is_some_and(|v| v.height > height && !v.alpha);
    let want = proxy_height.filter(|h| large(*h)).map(|height| Wanted {
        height,
        path: proxy::folder().map(|f| f.join(proxy::name(&bytes, height))),
    });
    // Without a cache folder the proxy goes next to the temporary copy and leaves with it.
    let scratch = match &want {
        Some(Wanted { path: None, .. }) => Some(TempFile::new(&[])?),
        _ => None,
    };
    let source = info.video.clone().map(|v| {
        Mutex::new(Source {
            decoder: Decoder::new(tools, &file.0, v),
            proxy: false,
        })
    });
    let open = Open {
        source,
        info,
        audio: OnceLock::new(),
        want,
        scratch,
        file,
        tools: tools.clone(),
    };
    // One kept from an earlier run is used straight away.
    if let (Some(path), Some(video)) = (open.want.as_ref().and_then(|w| w.path.as_ref()), &open.info.video) {
        if let Some(small) = proxy::check(tools, path, video) {
            open.use_proxy(path, small);
        }
    }
    Ok(open)
}

impl Open {
    fn needs_proxy(&self) -> bool {
        self.want.is_some() && self.source.as_ref().is_some_and(|s| s.lock().is_ok_and(|s| !s.proxy))
    }
}

impl Drop for Media {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.making.take() {
            let _ = thread.join();
        }
    }
}

impl Media {
    fn video_frame(&self, layer: &LayerId, at: usize, seconds: f64) -> Result<Option<Frame>, String> {
        let open = &self.files[at];
        let Some(source) = &open.source else {
            return Ok(None);
        };
        let mut source = source.lock().map_err(|_| "a decoder failed earlier")?;
        // The frame is chosen by the original's timing, which a proxy does not keep.
        let original = open.info.video.as_ref().ok_or("the file has no video")?;
        let index = original.index(seconds);
        let proxy = source.proxy;
        let (width, height) = (source.decoder.video().width, source.decoder.video().height);
        let mut cache = self.cache.lock().map_err(|_| "the frame cache failed earlier")?;
        let mut shown = self.shown.lock().map_err(|_| "the frame cache failed earlier")?;
        let wanted = (at, proxy, index);
        if let Some(rgba) = cache.get(wanted) {
            shown.insert(layer.clone(), wanted);
            return Ok(Some(Frame { width, height, rgba }));
        }
        // The picture to fall back on. A layer that has none yet is waited for, so that nothing is left out.
        let last = shown
            .get(layer)
            .copied()
            .filter(|k| self.live && k.0 == at && k.1 == proxy && cache.has(*k));
        let (number, rgba) = match last {
            None => (index, source.decoder.frame(index)?),
            Some(last) => match source.decoder.try_frame(index)? {
                Some(got) => got,
                None => {
                    self.stale.store(true, Ordering::SeqCst);
                    let rgba = cache.get(last).ok_or("the frame cache failed earlier")?;
                    return Ok(Some(Frame { width, height, rgba }));
                }
            },
        };
        if number != index {
            self.stale.store(true, Ordering::SeqCst);
        }
        cache.put((at, proxy, number), &rgba);
        shown.insert(layer.clone(), (at, proxy, number));
        Ok(Some(Frame { width, height, rgba }))
    }
}

impl MediaSource for Media {
    fn frame(&self, layer: &LayerId, seconds: f64) -> Result<Option<Frame>, String> {
        let Some(&at) = self.layers.get(layer) else {
            return self.stills.frame(layer, seconds);
        };
        let start = Instant::now();
        let frame = self.video_frame(layer, at, seconds);
        self.waited.fetch_add(start.elapsed().as_nanos() as u64, Ordering::SeqCst);
        frame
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
