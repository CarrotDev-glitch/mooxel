use crate::pass::Image;
use crate::{Frame, Gpu};

pub const MODES: [&str; 38] = [
    "normal",
    "multiply",
    "screen",
    "darken",
    "lighten",
    "difference",
    "exclusion",
    "hard-light",
    "overlay",
    "linear-burn",
    "classic-color-burn",
    "classic-color-dodge",
    "subtract",
    "divide",
    "classic-difference",
    "linear-light",
    "vivid-light",
    "pin-light",
    "hard-mix",
    "darker-color",
    "lighter-color",
    "stencil-alpha",
    "stencil-luma",
    "silhouette-alpha",
    "silhouette-luma",
    "alpha-add",
    "luminescent-premul",
    "color-dodge",
    "color-burn",
    "soft-light",
    "add",
    "linear-dodge",
    "hue",
    "saturation",
    "color",
    "luminosity",
    "dissolve",
    "dancing-dissolve",
];

impl Gpu {
    pub fn blend(&self, mode: &str, back: &Frame, src: &Frame) -> Result<Frame, String> {
        self.blend_seeded(mode, back, src, 0)
    }

    /// `seed` is the frame number. Only dancing dissolve uses it.
    pub fn blend_seeded(&self, mode: &str, back: &Frame, src: &Frame, seed: u32) -> Result<Frame, String> {
        self.download(&self.blend_images(mode, &self.upload(back)?, &self.upload(src)?, seed)?)
    }

    pub(crate) fn blend_images(&self, mode: &str, back: &Image, src: &Image, seed: u32) -> Result<Image, String> {
        let index = MODES
            .iter()
            .position(|m| *m == mode)
            .ok_or_else(|| format!("unsupported blend mode: {mode}"))?;
        if (back.width, back.height) != (src.width, src.height) {
            return Err("layer sizes differ".into());
        }
        let mut bytes = [0u8; 16];
        bytes[..4].copy_from_slice(&(index as u32).to_le_bytes());
        bytes[4..8].copy_from_slice(&seed.to_le_bytes());
        let uniform = self.buffer(&bytes, wgpu::BufferUsages::UNIFORM);
        self.draw_pass(include_str!("blend.wgsl"), back.width, back.height, &[back, src], &[uniform])
    }
}
