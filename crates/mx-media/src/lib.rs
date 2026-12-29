//! Media files, decoded by `ffmpeg` and `ffprobe` running as separate processes, so that a codec fault cannot take
//! the editor down.

mod audio;
mod probe;
mod proxy;
mod source;
mod video;

pub use audio::{decode_audio, RATE};
pub use probe::{probe, Info, Video};
pub use source::Media;
pub use video::Decoder;

use std::path::PathBuf;
use std::process::{Command, Stdio};

/// Where the two programs are.
#[derive(Debug, Clone)]
pub struct Tools {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
}

impl Tools {
    /// `MOOXEL_FFMPEG` and `MOOXEL_FFPROBE` if set, else the programs on `PATH`.
    pub fn find() -> Result<Self, String> {
        let pick = |var: &str, name: &str| {
            let path = std::env::var_os(var).map_or_else(|| PathBuf::from(name), PathBuf::from);
            let ran = command(&path).arg("-version").stdout(Stdio::null()).stderr(Stdio::null()).status();
            match ran {
                Ok(status) if status.success() => Ok(path),
                _ => Err(format!("{name} was not found: install FFmpeg or set {var}")),
            }
        };
        Ok(Self {
            ffmpeg: pick("MOOXEL_FFMPEG", "ffmpeg")?,
            ffprobe: pick("MOOXEL_FFPROBE", "ffprobe")?,
        })
    }
}

/// A command that reads nothing from the terminal and opens no console window.
fn command(program: &std::path::Path) -> Command {
    let mut c = Command::new(program);
    c.stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c
}
