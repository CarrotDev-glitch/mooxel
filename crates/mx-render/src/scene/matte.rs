//! Track mattes (`data-mfMatte`): another layer's picture decides where this one shows.

use super::{Scene, MAX_MATTE_DEPTH};
use crate::buffer::Buffer;
use crate::{sample, Frame};
use mx_model::{Layer, LayerId};
use serde_json::Value;

fn off(v: &Value) -> bool {
    v.as_bool() == Some(false) || v.as_f64() == Some(0.0) || v == "0"
}

/// Grows or shrinks by `by` pixels over a square window, as SVG `feMorphology` does. Outside the frame is empty.
fn choke(cover: &mut [f32], w: usize, by: f64) {
    let h = cover.len() / w;
    let r = by.abs().min(100.0).round() as usize;
    let grow = by > 0.0;
    for (len, lines, step, stride) in [(w, h, 1, w), (h, w, w, 1)] {
        let source = cover.to_vec();
        for line in 0..lines {
            for i in 0..len {
                let cut = i < r || i + r >= len;
                let mut v = source[line * stride + i * step];
                for j in i.saturating_sub(r)..(i + r + 1).min(len) {
                    let s = source[line * stride + j * step];
                    v = if grow { v.max(s) } else { v.min(s) };
                }
                cover[line * stride + i * step] = if cut && !grow && r > 0 { 0.0 } else { v };
            }
        }
    }
}

/// sRGB to linear light.
fn linear(v: f32) -> f32 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

impl Scene<'_> {
    fn matte_list(&self, layer: &Layer) -> Vec<Value> {
        match self.data_json(layer, "mfMatte") {
            Some(Value::Array(list)) => list.into_iter().filter(|m| !off(&m["v"])).take(8).collect(),
            _ => Vec::new(),
        }
    }

    /// Whether some layer uses this one as a matte and hides it.
    pub(super) fn hides_as_matte(&self, layer: &Layer) -> bool {
        self.project
            .layers
            .iter()
            .any(|l| l.id != layer.id && self.matte_list(l).iter().any(|m| !off(&m["h"]) && m["s"] == layer.id.0.as_str()))
    }

    /// Coverage of the canvas from the layer's mattes, or `None` if it has none.
    pub(super) fn matte(&mut self, layer: &Layer, depth: usize) -> Result<Option<Vec<f32>>, String> {
        let mut total: Option<Vec<f32>> = None;
        for m in self.matte_list(layer) {
            let Some(source) = m["s"].as_str().and_then(|s| self.project.layer(&LayerId(s.into()))) else {
                continue;
            };
            if source.id == layer.id {
                continue;
            }
            if depth >= MAX_MATTE_DEPTH {
                self.skip(layer, "track mattes nested too deeply");
                break;
            }
            let (w, h) = (self.size.0 as usize, self.size.1 as usize);
            let picture = if crate::scene::content::unported(self, source).is_some() {
                self.skip(layer, "matte source cannot be drawn");
                continue;
            } else {
                let drawn = self.draw(source, depth + 1, None)?;
                drawn.map(|d| self.gpu.download(&d)).transpose()?
            };
            let picture = picture.unwrap_or_else(|| Frame {
                width: self.size.0,
                height: self.size.1,
                rgba: vec![0; w * h * 4],
            });
            total.get_or_insert_with(|| vec![1.0; w * h]);
            let cover = self.coverage(layer, &m, &picture);
            for (t, c) in total.iter_mut().flatten().zip(cover) {
                *t *= c;
            }
        }
        Ok(total)
    }

    fn coverage(&self, layer: &Layer, m: &Value, picture: &Frame) -> Vec<f32> {
        let u = m["u"].as_str().unwrap_or("");
        let value = |prop: &str, default: f64, lo: f64, hi: f64| {
            sample::value(layer, &format!("mt:{u}:{prop}"), self.t, self.wrap)
                .or_else(|| m[prop].as_f64())
                .unwrap_or(default)
                .clamp(lo, hi)
        };
        let mode = m["m"].as_str().unwrap_or("a");
        let luma = match m["lw"].as_str() {
            Some("601") => [0.299, 0.587, 0.114],
            Some("2020") => [0.2627, 0.678, 0.0593],
            Some("avg") => [1.0 / 3.0; 3],
            Some("r") => [1.0, 0.0, 0.0],
            Some("g") => [0.0, 1.0, 0.0],
            Some("b") => [0.0, 0.0, 1.0],
            _ => [0.2126, 0.7152, 0.0722],
        };
        let by_luma = mode.starts_with('l');
        // Luma is read over black, so empty parts are dark. `cs: "l"` weighs it in linear light.
        let in_linear = m["cs"] == "l";
        let buffer = Buffer::from_frame(picture);
        let mut cover: Vec<f32> = buffer
            .data
            .iter()
            .map(|c| {
                if by_luma {
                    let [r, g, b] = [c[0], c[1], c[2]].map(|v| if in_linear { linear(v) } else { v });
                    r * luma[0] + g * luma[1] + b * luma[2]
                } else {
                    c[3]
                }
            })
            .collect();
        let w = buffer.width;
        let grow = value("e", 0.0, -100.0, 100.0) * self.px;
        if grow.abs() >= 0.5 {
            choke(&mut cover, w, grow);
        }
        let feather = value("f", 0.0, 0.0, 300.0) * self.px;
        if feather > 0.05 {
            let mut soft = Buffer {
                width: w,
                height: buffer.height,
                data: cover.iter().map(|v| [*v; 4]).collect(),
            };
            soft.blur(feather / 2.0, feather / 2.0);
            cover = soft.data.iter().map(|v| v[3]).collect();
        }
        let black = value("b", 0.0, 0.0, 99.0) / 100.0;
        let white = (value("w", 100.0, 1.0, 100.0) / 100.0).max((black + 0.01).min(1.0));
        let gamma = value("g", 1.0, 0.1, 4.0);
        let strength = value("o", 100.0, 0.0, 100.0) / 100.0;
        let inverted = mode.ends_with('i');
        for v in &mut cover {
            let mut x = ((f64::from(*v) - black) / (white - black)).clamp(0.0, 1.0).powf(1.0 / gamma);
            if inverted {
                x = 1.0 - x;
            }
            *v = (1.0 - strength * (1.0 - x)) as f32;
        }
        cover
    }
}
