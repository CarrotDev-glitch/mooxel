//! Small Motion JPEG copies of large video, for preview. They are kept between runs, named by what they were made
//! from, and can be made while the caller carries on.

use crate::{command, probe, Tools, Video};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

/// Kept proxies beyond this are removed, least recently used first.
const KEEP_BYTES: u64 = 4 * 1024 * 1024 * 1024;
/// Part of every file name. Raise it when the way proxies are made changes.
const VERSION: u32 = 1;

/// Where proxies are kept: `MOOXEL_CACHE`, else the user's cache folder. `None` if there is no such folder.
pub(crate) fn folder() -> Option<PathBuf> {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    var("MOOXEL_CACHE").or_else(|| {
        let base = if cfg!(windows) {
            var("LOCALAPPDATA")?
        } else {
            var("XDG_CACHE_HOME").or_else(|| var("HOME").map(|h| h.join(".cache")))?
        };
        Some(base.join("Mooxel").join("proxies"))
    })
}

/// A name that stays the same from run to run for the same file and height (FNV-1a over the file).
pub(crate) fn name(bytes: &[u8], height: u32) -> String {
    let hash = bytes
        .iter()
        .fold(0xcbf2_9ce4_8422_2325u64, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
    format!("v{VERSION}-{hash:016x}-{}-{height}.mov", bytes.len())
}

/// The description of the proxy at `path`, if it is there and matches the original frame for frame.
pub(crate) fn check(tools: &Tools, path: &Path, original: &Video) -> Option<Video> {
    let mut small = probe(tools, path).ok()?.video?;
    if small.times.len() != original.times.len() {
        return None;
    }
    small.matrix = "bt601";
    // Marks it as recently used.
    if let Ok(file) = File::options().append(true).open(path) {
        let _ = file.set_modified(SystemTime::now());
    }
    Some(small)
}

/// Makes the proxy at `to`. It appears there only when complete. Gives up soon after `stop` is set.
pub(crate) fn make(tools: &Tools, from: &Path, to: &Path, video: &Video, height: u32, stop: &AtomicBool) -> Result<Video, String> {
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    let folder = to.parent().ok_or("the proxy has no folder")?;
    std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let part = to.with_extension(format!("{}-{}.part", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)));
    let done = encode(tools, from, &part, video, height, stop)
        .and_then(|()| check(tools, &part, video).ok_or_else(|| "the proxy's frames do not match the original's".to_string()))
        .and_then(|small| match std::fs::rename(&part, to) {
            Ok(()) => Ok(small),
            // Another copy of the program may have made it meanwhile.
            Err(e) => check(tools, to, video).ok_or_else(|| e.to_string()),
        });
    let _ = std::fs::remove_file(&part);
    done
}

/// Removes the least recently used proxies while there are more than [`KEEP_BYTES`], sparing `used`.
pub(crate) fn trim(folder: &Path, used: &[PathBuf]) {
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    let mut files: Vec<_> = entries
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "mov"))
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            Some((meta.modified().ok()?, meta.len(), e.path()))
        })
        .collect();
    files.sort();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    for (_, size, path) in files {
        if total <= KEEP_BYTES {
            break;
        }
        if !used.contains(&path) && std::fs::remove_file(&path).is_ok() {
            total -= size;
        }
    }
}

fn encode(tools: &Tools, from: &Path, to: &Path, video: &Video, height: u32, stop: &AtomicBool) -> Result<(), String> {
    let even = |v: u64| (v / 2).max(1) * 2;
    let h = even(u64::from(height));
    let w = even(u64::from(video.width) * h / u64::from(video.height));
    // Frame `n` is stamped n/30 s, so none are merged or repeated whatever the original's timing.
    let filter = format!(
        "scale={w}:{h}:in_color_matrix={}:flags=bilinear+accurate_rnd+full_chroma_int,format=rgb24,\
         scale=out_color_matrix=bt601:out_range=full,format=yuvj420p,setsar=1,settb=1/30,setpts=N",
        video.matrix
    );
    let mut child = command(&tools.ffmpeg)
        .args(["-v", "quiet", "-nostdin", "-y", "-protocol_whitelist", "file", "-i"])
        .arg(from)
        .args(["-map", "0:V:0", "-an", "-sn", "-dn", "-vf", &filter, "-fps_mode", "passthrough"])
        .args(["-enc_time_base", "1:30", "-c:v", "mjpeg", "-q:v", "3", "-f", "mov"])
        .arg(to)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("ffmpeg did not start: {e}"))?;
    loop {
        if stop.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("stopped".into());
        }
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(status) if status.success() => return Ok(()),
            Some(_) => return Err("ffmpeg could not make the proxy".into()),
            None => std::thread::sleep(Duration::from_millis(20)),
        }
    }
}
