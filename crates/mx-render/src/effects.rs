//! Blur, glow, shadow and keying.

use crate::pass::Image;
use crate::{Frame, Gpu};

/// Parameters of the editor's chroma and luma key shader, in its own units.
#[derive(Debug, Clone, Copy)]
pub struct Key {
    /// Key by luma range instead of by colour.
    pub luma: bool,
    pub tolerance: f32,
    pub softness: f32,
    pub spill: f32,
    pub low: f32,
    pub high: f32,
    pub luma_softness: f32,
    pub invert: bool,
    pub colour: [f32; 3],
}

impl Gpu {
    /// A Gaussian blur on a canvas grown by three standard deviations per side. Returns that margin.
    pub(crate) fn gaussian_padded(&self, frame: &Image, sigma: f64) -> Result<(Image, u32), String> {
        let pad = (3.0 * sigma.min(100.0)).ceil() as u32;
        let (w, h) = (frame.width + 2 * pad, frame.height + 2 * pad);
        let shader = include_str!("blur.wgsl");
        let first = self.run(shader, w, h, &[frame], &[&[1.0, 0.0, sigma as f32, pad as f32]])?;
        let second = self.run(shader, w, h, &[&first], &[&[0.0, 1.0, sigma as f32, 0.0]])?;
        Ok((second, pad))
    }

    /// Gaussian blur, as CSS `blur()`: `sigma` is the standard deviation in pixels. Edges fade out.
    pub fn gaussian(&self, frame: &Frame, sigma: f64) -> Result<Frame, String> {
        if sigma <= 0.0 {
            return Ok(Frame {
                width: frame.width,
                height: frame.height,
                rgba: frame.rgba.clone(),
            });
        }
        let (big, pad) = self.gaussian_padded(&self.upload(frame)?, sigma)?;
        let big = self.download(&big)?;
        let row = frame.width as usize * 4;
        let skip = pad as usize * 4;
        let rgba = big
            .rgba
            .chunks(big.width as usize * 4)
            .skip(pad as usize)
            .take(frame.height as usize)
            .flat_map(|line| &line[skip..skip + row])
            .copied()
            .collect();
        Ok(Frame {
            width: frame.width,
            height: frame.height,
            rgba,
        })
    }

    /// A drop shadow behind the layer, following its alpha.
    pub fn drop_shadow(&self, frame: &Frame, offset: [i32; 2], sigma: f64, colour: [u8; 4]) -> Result<Frame, String> {
        let (w, h) = (i64::from(frame.width), i64::from(frame.height));
        let mut shadow = Frame {
            width: frame.width,
            height: frame.height,
            rgba: vec![0; frame.rgba.len()],
        };
        for (i, out) in shadow.rgba.chunks_mut(4).enumerate() {
            let x = i as i64 % w - i64::from(offset[0]);
            let y = i as i64 / w - i64::from(offset[1]);
            let alpha = if (0..w).contains(&x) && (0..h).contains(&y) {
                frame.rgba[((y * w + x) * 4 + 3) as usize]
            } else {
                0
            };
            let a = (u32::from(alpha) * u32::from(colour[3]) + 127) / 255;
            out.copy_from_slice(&[colour[0], colour[1], colour[2], a as u8]);
        }
        let shadow = self.gaussian(&shadow, sigma)?;
        let both = self.blend("normal", &shadow, frame)?;
        self.pass(include_str!("unpremultiply.wgsl"), frame.width, frame.height, &[&both], &[&[1.0]])
    }

    /// The editor's glow: light above `threshold` spread over `radius` pixels.
    pub fn glow(&self, frame: &Frame, threshold: f32, radius: f32, strength: f32) -> Result<Frame, String> {
        let p = [frame.width as f32, frame.height as f32, threshold, radius, strength];
        self.pass(include_str!("glow.wgsl"), frame.width, frame.height, &[frame], &[&p])
    }

    /// The editor's video blur: a disc, or along a line if `angle` (radians) is given.
    pub fn video_blur(&self, frame: &Frame, radius: f32, angle: Option<f32>) -> Result<Frame, String> {
        let p = [
            frame.width as f32,
            frame.height as f32,
            radius,
            angle.unwrap_or(0.0),
            f32::from(u8::from(angle.is_some())),
        ];
        self.pass(include_str!("discblur.wgsl"), frame.width, frame.height, &[frame], &[&p])
    }

    pub fn key(&self, frame: &Frame, k: Key) -> Result<Frame, String> {
        let flag = |v: bool| f32::from(u8::from(v));
        let [r, g, b] = k.colour;
        let p = [
            flag(k.luma),
            k.tolerance,
            k.softness,
            k.spill,
            k.low,
            k.high,
            k.luma_softness,
            flag(k.invert),
            r,
            g,
            b,
        ];
        self.pass(include_str!("key.wgsl"), frame.width, frame.height, &[frame], &[&p])
    }
}
