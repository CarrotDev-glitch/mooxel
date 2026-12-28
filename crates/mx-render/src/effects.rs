//! Blur, glow, shadow and keying.

use crate::mask;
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

/// How many mask coverages [`Gpu::mask_cover`] keeps.
const KEPT_COVERS: usize = 8;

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

    /// A Gaussian blur that keeps the picture's size.
    pub(crate) fn blur_within(&self, frame: &Image, sigma: f64) -> Result<Image, String> {
        let (w, h, sigma) = (frame.width, frame.height, sigma.min(100.0));
        let shader = include_str!("blur.wgsl");
        let blur = |image: &Image, sigma: f64| {
            let sigma = sigma as f32;
            let first = self.run(shader, image.width, image.height, &[image], &[&[1.0, 0.0, sigma, 0.0]])?;
            self.run(shader, image.width, image.height, &[&first], &[&[0.0, 1.0, sigma, 0.0]])
        };
        // The cost of a blur grows with its radius, so a wide one is done on a smaller copy.
        let mut scale = 1u32;
        while sigma / f64::from(scale) > 6.0 && scale < 16 {
            scale *= 2;
        }
        if scale == 1 {
            return blur(frame, sigma);
        }
        let s = f64::from(scale);
        let small = self.run(
            include_str!("blur_down.wgsl"),
            w.div_ceil(scale),
            h.div_ceil(scale),
            &[frame],
            &[&[s as f32]],
        )?;
        // Averaging down and interpolating up blur a little themselves.
        let own = (s * s - 1.0) / 12.0 + s * s / 6.0;
        let small = blur(&small, (sigma * sigma - own).sqrt() / s)?;
        self.run(include_str!("blur_up.wgsl"), w, h, &[&small], &[&[s as f32]])
    }

    /// CSS `drop-shadow()` on the GPU, keeping the picture's size. `offset` and `sigma` are in pixels.
    pub(crate) fn shadow_within(&self, image: &Image, offset: [f64; 2], sigma: f64, colour: [f32; 4]) -> Result<Image, String> {
        let (w, h) = (image.width, image.height);
        let [r, g, b, a] = colour;
        let p = [offset[0] as f32, offset[1] as f32, 0.0, 0.0, r, g, b, a];
        let mut shadow = self.run(include_str!("shadow.wgsl"), w, h, &[image], &[&p])?;
        if sigma > 0.05 {
            shadow = self.blur_within(&shadow, sigma)?;
        }
        self.run(include_str!("under.wgsl"), w, h, &[image, &shadow], &[&[0.0]])
    }

    /// Coverage values as a picture for [`Gpu::covered`].
    pub(crate) fn upload_cover(&self, cover: &[f32], (width, height): (u32, u32)) -> Result<Image, String> {
        let rgba = cover
            .iter()
            .flat_map(|v| [0, 0, 0, (v.clamp(0.0, 1.0) * 255.0).round() as u8])
            .collect();
        self.upload(&Frame { width, height, rgba })
    }

    /// The picture with its alpha multiplied by that of `cover`, which has the same size.
    pub(crate) fn covered(&self, image: &Image, cover: &Image) -> Result<Image, String> {
        self.run(include_str!("cover.wgsl"), image.width, image.height, &[image, cover], &[&[0.0]])
    }

    /// The coverage of a layer's masks, or `None` if no mask is active. Working it out is slow with a feather, so
    /// the last few are kept for masks that do not move.
    pub(crate) fn mask_cover(
        &self,
        masks: &[mask::Mask],
        layer: [f64; 2],
        offset: [f64; 2],
        size: (u32, u32),
    ) -> Result<Option<Image>, String> {
        if masks.is_empty() {
            return Ok(None);
        }
        let key = format!("{masks:?}{layer:?}{offset:?}{size:?}");
        let mut kept = self.covers.lock().map_err(|e| e.to_string())?;
        if let Some(i) = kept.iter().position(|(k, _)| *k == key) {
            let found = kept.remove(i);
            let image = found.1.clone();
            kept.push(found);
            return Ok(Some(image));
        }
        let Some(cover) = mask::coverage_in(masks, layer, offset, size.0, size.1) else {
            return Ok(None);
        };
        let image = self.upload_cover(&cover, size)?;
        if kept.len() >= KEPT_COVERS {
            kept.remove(0);
        }
        kept.push((key, image.clone()));
        Ok(Some(image))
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

#[cfg(test)]
mod tests {
    use crate::{buffer::Buffer, Frame, Gpu};

    /// Colour differences in nearly transparent pixels do not show, so colours are compared as they are seen.
    fn worst(a: &Frame, b: &Frame) -> u8 {
        let seen = |p: &[u8]| {
            let a = u32::from(p[3]);
            [0, 1, 2, 3].map(|i| if i == 3 { p[3] } else { ((u32::from(p[i]) * a + 127) / 255) as u8 })
        };
        let pairs = a.rgba.chunks(4).zip(b.rgba.chunks(4));
        pairs
            .flat_map(|(a, b)| seen(a).into_iter().zip(seen(b)).map(|(a, b)| a.abs_diff(b)))
            .max()
            .unwrap_or(0)
    }

    #[test]
    fn gpu_shadow_and_mask_match_the_cpu() {
        let gpu = Gpu::new().unwrap();
        let (width, height) = (96, 64);
        let rgba = (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .flat_map(|(x, y)| {
                let inside = (20..60).contains(&x) && (15..45).contains(&y);
                [200, 120, (x * 2) as u8, if inside { 255 - (y * 2) as u8 } else { 0 }]
            })
            .collect();
        let frame = Frame { width, height, rgba };
        let image = gpu.upload(&frame).unwrap();

        for (offset, sigma) in [([8.0, 6.0], 0.0), ([7.5, -3.25], 0.0), ([10.0, 8.0], 4.0), ([-5.5, 2.5], 9.0)] {
            let colour = [0.1, 0.2, 0.6, 0.7];
            let mut buffer = Buffer::from_frame(&frame);
            buffer.drop_shadow(offset[0], offset[1], sigma, colour);
            let got = gpu.shadow_within(&image, offset, sigma, colour).unwrap();
            let off = worst(&gpu.download(&got).unwrap(), &buffer.to_frame());
            assert!(off <= 3, "shadow {offset:?} {sigma}: off by {off}");
        }

        // Wide blurs are done at a reduced size, so they are only close. The shadow is well inside the frame, as
        // the room the renderer leaves around a layer makes it.
        let (w, h) = (320, 256);
        let rgba = (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .flat_map(|(x, y)| {
                [
                    0,
                    0,
                    0,
                    if (110..210).contains(&x) && (90..170).contains(&y) {
                        255
                    } else {
                        0
                    },
                ]
            })
            .collect();
        let big = Frame { width: w, height: h, rgba };
        let uploaded = gpu.upload(&big).unwrap();
        for sigma in [7.0, 12.0, 20.0, 30.0] {
            let mut buffer = Buffer::from_frame(&big);
            buffer.blur(sigma, sigma);
            let got = gpu.blur_within(&uploaded, sigma).unwrap();
            let off = worst(&gpu.download(&got).unwrap(), &buffer.to_frame());
            println!("sigma {sigma}: off by {off}");
            assert!(off <= 6, "blur {sigma}: off by {off}");
        }

        let cover: Vec<f32> = (0..width * height).map(|i| (i % width) as f32 / width as f32).collect();
        let mut buffer = Buffer::from_frame(&frame);
        for (c, m) in buffer.data.iter_mut().zip(&cover) {
            *c = c.map(|v| v * m);
        }
        let cover = gpu.upload_cover(&cover, (width, height)).unwrap();
        let got = gpu.covered(&image, &cover).unwrap();
        let off = worst(&gpu.download(&got).unwrap(), &buffer.to_frame());
        assert!(off <= 2, "mask: off by {off}");
    }
}
