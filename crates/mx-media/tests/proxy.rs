//! Proxies, and pictures that are not waited for. One test, because it sets `MOOXEL_CACHE` for the whole process.

use mx_media::{Media, Tools};
use mx_model::{LayerId, Project};
use mx_render::media::MediaSource;
use serde_json::json;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

/// Twenty seconds at 25 fps. Frame `n` is flat grey with luma `16 + 4 (n mod 50)`.
const RAMP: &str = "color=black:s=64x36:r=25:d=20,format=yuv420p,geq=lum='16+4*mod(N,50)':cb=128:cr=128";

fn number(rgba: &[u8]) -> usize {
    (f64::from(rgba[0]) * 219.0 / 255.0 / 4.0).round() as usize
}

fn base64(bytes: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |n, (i, &b)| n | u32::from(b) << (16 - 8 * i));
        for i in 0..4 {
            out.push(if i <= chunk.len() {
                T[(n >> (18 - 6 * i) & 63) as usize] as char
            } else {
                '='
            });
        }
    }
    out
}

fn project(path: &Path, layers: usize) -> Project {
    let url = format!("data:video/mp4;base64,{}", base64(&std::fs::read(path).unwrap()));
    let list: Vec<_> = (0..layers)
        .map(|i| {
            let media = json!({"kind": "video", "data": {"assetId": "s"}});
            json!({"id": format!("v{i}"), "type": "image", "css": "", "media": media})
        })
        .collect();
    let doc = json!({"schema": "mooxel.project", "version": 1,
        "assets": [{"id": "s", "name": "ramp", "kind": "video", "data": url}],
        "doc": {"v": 1, "duration": 20, "layers": list, "state": {}}});
    mx_import::import(&doc.to_string()).unwrap()
}

/// Checks frames forwards, then back, which seeks.
fn exact(media: &Media, layer: &LayerId, size: (u32, u32)) {
    for n in [0, 1, 2, 130, 449, 7] {
        let frame = media.frame(layer, n as f64 / 25.0).unwrap().unwrap();
        assert_eq!((frame.width, frame.height), size);
        assert_eq!(number(&frame.rgba), n % 50, "frame {n}, luma {}", frame.rgba[0]);
    }
}

fn kept(folder: &Path, extension: &str) -> Vec<std::path::PathBuf> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == extension))
        .collect()
}

fn finish(media: &Media) {
    let start = Instant::now();
    while media.proxies_pending() > 0 {
        assert!(start.elapsed() < Duration::from_secs(60), "the proxy was not made");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(media.take_proxy_errors(), Vec::<String>::new());
}

#[test]
fn proxies_are_kept_and_live_pictures_catch_up() {
    let tools = match Tools::find() {
        Ok(tools) => tools,
        Err(e) => {
            assert!(std::env::var_os("MOOXEL_REQUIRE_FFMPEG").is_none(), "{e}");
            eprintln!("SKIPPED: {e}");
            return;
        }
    };
    let folder = std::env::temp_dir().join(format!("mx-proxy-test-{}", std::process::id()));
    let cache = folder.join("cache");
    std::fs::create_dir_all(&folder).unwrap();
    std::env::set_var("MOOXEL_CACHE", &cache);
    let path = folder.join("ramp.mp4");
    let status = Command::new(&tools.ffmpeg)
        .args([
            "-v", "error", "-y", "-f", "lavfi", "-i", RAMP, "-c:v", "libx264", "-qp", "0", "-g", "250",
        ])
        .arg(&path)
        .status()
        .unwrap();
    assert!(status.success());
    let project = project(&path, 5);
    let layer = &project.layers[0].id;

    // Dropped while the copy is being made: nothing half-made stays.
    drop(Media::with_background_proxies(&tools, &project, 18).unwrap());
    assert_eq!(kept(&cache, "part"), Vec::<std::path::PathBuf>::new());
    for file in kept(&cache, "mov") {
        std::fs::remove_file(file).unwrap();
    }

    // Made in the background, and used once ready.
    let media = Media::with_background_proxies(&tools, &project, 18).unwrap();
    assert_eq!(media.natural_size(layer), Some((64, 36)));
    finish(&media);
    assert_eq!((media.proxies(), media.problems.len()), (1, 0));
    exact(&media, layer, (32, 18));
    drop(media);

    // Kept for next time.
    assert_eq!(kept(&cache, "mov").len(), 1);
    let media = Media::with_background_proxies(&tools, &project, 18).unwrap();
    assert_eq!((media.proxies(), media.proxies_pending()), (1, 0));
    exact(&media, layer, (32, 18));
    drop(media);

    // A damaged copy is made again.
    std::fs::write(&kept(&cache, "mov")[0], b"broken").unwrap();
    let media = Media::with_proxies(&tools, &project, 18).unwrap();
    assert_eq!((media.proxies(), media.problems.len()), (1, 0), "{:?}", media.problems);
    exact(&media, layer, (32, 18));
    drop(media);

    // Live: five layers reading five places of one file, more than there are decoding processes. Each gets its
    // first picture at once, and after a jump all of them arrive without anything waiting for them.
    let mut media = Media::new(&tools, &project).unwrap();
    media.set_live(true);
    for (i, l) in project.layers.iter().enumerate() {
        let frame = media.frame(&l.id, i as f64).unwrap().unwrap();
        assert_eq!(number(&frame.rgba), i * 25 % 50);
    }
    assert!(!media.take_stale());
    let mut arrived = [false; 5];
    let start = Instant::now();
    while arrived != [true; 5] {
        assert!(start.elapsed() < Duration::from_secs(60), "arrived: {arrived:?}");
        for (i, l) in project.layers.iter().enumerate() {
            let n = 300 + 30 * i;
            let frame = media.frame(&l.id, n as f64 / 25.0).unwrap().unwrap();
            // Until it arrives the layer keeps a picture; once it has, it stays.
            arrived[i] |= number(&frame.rgba) == n % 50 && !media.take_stale();
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(media);
    let _ = std::fs::remove_dir_all(&folder);
}
