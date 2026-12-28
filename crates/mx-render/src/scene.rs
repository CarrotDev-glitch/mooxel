//! A project and a time give a frame. Every value is read through `mx-model`, so both file formats take the
//! same path. What is not drawn is listed in [`Rendered::skipped`]; nothing is left out silently.
//!
//! Per layer, bottom first: content in a padded box, transition, rounded clip, CSS filter and layer effects,
//! masks, transform and opacity, track matte, blend mode.

mod boxes;
mod content;
mod matte;
mod motion;
mod time;
pub use time::{clips, source_time, Clip};

use crate::easing::Wrap;
use crate::layer::Placement;
use crate::media::MediaSource;
use crate::pass::Image;
use crate::sample;
use crate::screen::Picture;
use crate::{buffer::Buffer, css, layer_fx, mask, style, Frame, Gpu};
use mx_model::{Format, Geometry, Layer, LayerId, Project};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy)]
pub struct Options {
    /// What tracks do after their last key. The files do not store this.
    pub wrap: Wrap,
}

impl Default for Options {
    fn default() -> Self {
        Self { wrap: Wrap::Clamp }
    }
}

#[derive(Debug)]
pub struct Rendered {
    pub frame: Frame,
    /// What the project asks for that is not in the picture, one line each.
    pub skipped: Vec<String>,
}

/// Largest padding round a box for shadows and effects, in CSS pixels, as the editor caps it.
const MAX_PAD: f64 = 900.0;
const MAX_MATTE_DEPTH: usize = 4;

/// The editor's artboard in CSS pixels.
pub fn artboard(project: &Project) -> [f64; 2] {
    match project.format {
        Format::Template => project
            .reference_size()
            .map(|(w, h)| [sample::number(&w), sample::number(&h)])
            .filter(|v| v[0] > 0.0 && v[1] > 0.0)
            .unwrap_or([560.0, 315.0]),
        Format::Project => {
            let ratio = project.rest.get("doc").and_then(|d| d["ratio"].as_str()).unwrap_or("");
            match ratio.split(' ').next() {
                Some("1:1") => [400.0, 400.0],
                Some("9:16") => [220.0, 391.0],
                Some("4:5") => [320.0, 400.0],
                _ => [560.0, 315.0],
            }
        }
    }
}

/// Everything about one render that layers share.
pub(crate) struct Scene<'a> {
    gpu: &'a Gpu,
    project: &'a Project,
    media: &'a dyn MediaSource,
    t: f64,
    wrap: Wrap,
    size: (u32, u32),
    /// Artboard in CSS pixels.
    board: [f64; 2],
    /// Output pixels per CSS pixel.
    px: f64,
    clips: BTreeMap<LayerId, time::Clip>,
    dips: BTreeMap<LayerId, time::Dip>,
    skipped: BTreeSet<String>,
}

impl<'a> Scene<'a> {
    fn skip(&mut self, layer: &Layer, what: &str) {
        let name = layer.name.as_deref().unwrap_or(&layer.id.0);
        self.skipped.insert(format!("{name}: {what}"));
    }

    fn doc(&self) -> Option<&'a Value> {
        self.project.rest.get("doc")
    }

    fn data(&self, layer: &Layer, attr: &str) -> Option<String> {
        if self.project.format != Format::Project {
            return None;
        }
        self.project.data_attr(&layer.id, attr).ok().flatten().filter(|s| !s.is_empty())
    }

    fn data_json(&self, layer: &Layer, attr: &str) -> Option<Value> {
        serde_json::from_str(&self.data(layer, attr)?).ok()
    }

    /// Whether the layer is `display: none`, from its CSS or the layer panel. Such a layer is empty even as a matte.
    fn removed(&self, layer: &Layer, styles: &BTreeMap<String, String>) -> bool {
        styles.get("display").is_some_and(|s| s == "none")
            || self.project.format == Format::Project
                && self
                    .project
                    .state("t", &LayerId("m".into()))
                    .and_then(|m| m[&layer.id.0]["visible"].as_bool())
                    == Some(false)
    }

    /// Whether the editor's layer panel, track switches or CSS hide the layer at any time.
    fn hidden(&self, layer: &Layer, styles: &BTreeMap<String, String>) -> bool {
        if self.removed(layer, styles) || styles.get("visibility").is_some_and(|s| s == "hidden") {
            return true;
        }
        if self.project.format != Format::Project {
            return false;
        }
        let tracks = self.doc().and_then(|d| d["p1"]["trk"].as_object());
        let on = |v: &Value| v.as_bool() == Some(true) || v.as_f64().is_some_and(|v| v != 0.0);
        tracks.is_some_and(|t| {
            t.values().any(|v| on(&v["solo"])) && self.clips.contains_key(&layer.id) && !t.get(&layer.id.0).is_some_and(|v| on(&v["solo"]))
        })
    }

    fn visible_now(&self, layer: &Layer) -> bool {
        self.clips
            .get(&layer.id)
            .is_none_or(|c| self.t >= c.start - 1e-3 && self.t <= c.end + 1e-3)
    }

    /// Box, transform and opacity of a layer at the current time, in CSS pixels.
    fn layout(&mut self, layer: &Layer, styles: &BTreeMap<String, String>) -> Result<Option<Layout>, String> {
        let board = self.board;
        let geometry = self.project.geometry(&layer.id).map_err(|e| e.to_string())?;
        let get = |k: &str| styles.get(k).map(String::as_str).unwrap_or("");
        let (mut origin, mut size, transform, opacity) = match geometry {
            Some(Geometry::Relative { x, y, w, h }) => {
                let Some(h) = h else { return Ok(None) };
                (
                    [sample::number(&x) * board[0], sample::number(&y) * board[1]],
                    [sample::number(&w) * board[0], sample::number(&h) * board[1]],
                    get("transform").to_string(),
                    get("opacity").to_string(),
                )
            }
            Some(Geometry::Css {
                left,
                top,
                width,
                height,
                transform,
                opacity,
                translate,
            }) => {
                let (Some(w), Some(h)) = (css::length(&width, board[0]), css::length(&height, board[1])) else {
                    return Ok(None);
                };
                let mut at = [
                    css::length(&left, board[0]).unwrap_or(0.0),
                    css::length(&top, board[1]).unwrap_or(0.0),
                ];
                let shift = css::words(&translate);
                for (i, v) in shift.iter().take(2).enumerate() {
                    at[i] += css::length(v, [w, h][i]).unwrap_or(0.0);
                }
                (at, [w, h], transform, opacity)
            }
            None => return Ok(None),
        };
        let (t, wrap) = (self.t, self.wrap);
        let key = |name| sample::value(layer, name, t, wrap);
        for (i, name) in ["posX", "posY"].into_iter().enumerate() {
            if let Some(v) = key(name) {
                origin[i] = v / 100.0 * board[i];
            }
        }
        for (i, name) in ["width", "height"].into_iter().enumerate() {
            if let Some(v) = key(name) {
                size[i] = v / 100.0 * board[i];
            }
        }
        // The editor's layout snaps a still box to whole CSS pixels. Animated boxes move by fractions.
        if self.project.format == Format::Template && layer.keys.as_ref().is_none_or(BTreeMap::is_empty) {
            origin = origin.map(f64::round);
            size = size.map(f64::round);
        }
        let mut transform = css::transforms(&transform, size).unwrap_or_else(|e| {
            self.skip(layer, &e);
            Vec::new()
        });
        let (rotation, scale) = (key("rotation"), key("scale"));
        if rotation.is_some() || scale.is_some() {
            let base_rotation = transform.iter().find_map(|t| match t {
                style::Transform::Rotate(a) => Some(*a),
                _ => None,
            });
            let base_scale = transform.iter().find_map(|t| match t {
                style::Transform::Scale2(x, _) | style::Transform::Scale(x) => Some(*x),
                _ => None,
            });
            transform = vec![
                style::Transform::Rotate(rotation.or(base_rotation).unwrap_or(0.0)),
                style::Transform::Scale(scale.map(|s| s / 100.0).or(base_scale).unwrap_or(1.0)),
            ];
        }
        // A motion path moves the layer's centre, over whatever its position keys say.
        let motion = match self.project.format {
            Format::Template => layer.extra.get("mpath").and_then(Value::as_str).map(String::from),
            Format::Project => self.data(layer, "mfMpath"),
        };
        if let Some(place) = motion.and_then(|m| motion::place(&m, board, t)) {
            origin = [0, 1].map(|i| place.centre[i] - size[i] / 2.0);
            if let Some(angle) = place.rotation {
                let scaled = transform.iter().find_map(|t| match t {
                    style::Transform::Scale2(x, _) | style::Transform::Scale(x) => Some(*x),
                    _ => None,
                });
                transform = vec![style::Transform::Rotate(angle), style::Transform::Scale(scaled.unwrap_or(1.0))];
            }
        }
        // The editor's anchor point tool sets this and moves the box to match.
        let pivot = css::transform_origin(get("transform-origin"), size).unwrap_or_else(|e| {
            self.skip(layer, &e);
            None
        });
        let opacity = key("opacity").map(|v| v / 100.0).or_else(|| opacity.parse().ok()).unwrap_or(1.0);
        Ok(Some(Layout {
            origin: origin.map(|v| v * self.px),
            size: size.map(|v| v * self.px),
            css_size: size,
            transform,
            pivot,
            opacity: opacity.clamp(0.0, 1.0),
        }))
    }

    fn effects(&mut self, layer: &Layer) -> Vec<layer_fx::Effect> {
        let list = match self.project.effects(&layer.id) {
            Ok(list) => list,
            Err(e) => {
                self.skip(layer, &format!("layer effects: {e}"));
                return Vec::new();
            }
        };
        list.into_iter()
            .take(64)
            .filter(|e| e.on != Some(false))
            .map(|e| {
                let mut values = e.p;
                match self.project.format {
                    Format::Project => {
                        if let Some(u) = &e.u {
                            self.effect_keys(layer, u, &mut values);
                        }
                    }
                    Format::Template => template_effect_keys(e.extra.get("keys"), self.t, self.wrap, &mut values),
                }
                layer_fx::Effect { id: e.id, values }
            })
            .collect()
    }

    /// `mx:<effect>:<param>` tracks; colours have one track per channel.
    fn effect_keys(&self, layer: &Layer, u: &str, values: &mut serde_json::Map<String, Value>) {
        let prefix = format!("mx:{u}:");
        let mut colours: BTreeMap<&str, [Option<f64>; 3]> = BTreeMap::new();
        for name in layer.keys.iter().flat_map(BTreeMap::keys) {
            let Some(param) = name.strip_prefix(&prefix) else { continue };
            let Some(v) = sample::value(layer, name, self.t, self.wrap) else {
                continue;
            };
            match param.split_once('.') {
                Some((param, channel)) => {
                    let i = ["r", "g", "b"].iter().position(|c| *c == channel);
                    if let Some(i) = i {
                        colours.entry(param).or_default()[i] = Some(v);
                    }
                }
                None => {
                    values.insert(param.into(), v.into());
                }
            }
        }
        for (param, channels) in colours {
            let base = values.get(param).and_then(Value::as_str).and_then(|s| css::colour(s).ok());
            let hex: String = (0..3)
                .map(|i| {
                    let v = channels[i].unwrap_or_else(|| base.map_or(0.0, |b| f64::from(b[i]) * 255.0));
                    format!("{:02x}", v.round().clamp(0.0, 255.0) as u8)
                })
                .collect();
            values.insert(param.into(), format!("#{hex}").into());
        }
    }

    /// Draws one layer on a canvas-sized frame: everything but its blend mode. `None` if nothing shows.
    ///
    /// With `onto`, an opaque canvas, a normal layer without a matte is drawn on it directly and `None` is
    /// returned, as there is nothing left to blend.
    fn draw(&mut self, layer: &Layer, depth: usize, onto: Option<&Image>) -> Result<Option<Image>, String> {
        let styles = self.project.style(&layer.id).map_err(|e| e.to_string())?;
        // A matte source (depth above 0) is drawn whether or not its clip is running, as in the editor, which
        // only hides such a layer with `visibility` and overrides that for the matte picture.
        if depth == 0 && !self.visible_now(layer) || self.removed(layer, &styles) {
            return Ok(None);
        }
        let Some(mut layout) = self.layout(layer, &styles)? else {
            if !matches!(layer.kind.as_deref(), Some("text")) {
                self.skip(layer, "no box to draw");
            } else {
                self.skip(layer, "text (Phase 6)");
            }
            return Ok(None);
        };
        let clip = self.clips.get(&layer.id).copied();
        let data = layer.extra.get("media").and_then(|m| m.get("data"));
        layout.opacity *= time::fade(data, clip, self.t);
        let dip = self.dips.get(&layer.id).copied();
        if dip.is_some_and(|d| d.hidden) {
            return Ok(None);
        }
        let px = self.px;
        if layout.size[0] < 0.01 || layout.size[1] < 0.01 {
            return Ok(None);
        }

        let effects = self.effects(layer);
        // With layer effects the painted filter includes them, so the user's own filter is kept aside.
        let filter_text = if effects.is_empty() || self.project.format == Format::Template {
            styles.get("filter").cloned().unwrap_or_default()
        } else {
            self.data(layer, "mfxBase").unwrap_or_default()
        };
        let filters = css::filters(&filter_text).unwrap_or_else(|e| {
            self.skip(layer, &e);
            Vec::new()
        });
        let spread = effects.iter().map(layer_fx::Effect::spread).sum::<f64>()
            + filters
                .iter()
                .map(|f| match f {
                    css::ElementFilter::Plain(style::Filter::Blur(r)) => 3.0 * r,
                    css::ElementFilter::Shadow(s) => s.offset[0].abs().max(s.offset[1].abs()) + 3.0 * s.blur,
                    css::ElementFilter::Plain(_) => 0.0,
                })
                .sum::<f64>()
            + content::overflow(self, layer, &styles);
        let pad = (spread.clamp(0.0, MAX_PAD) * px).ceil() + 2.0;
        let start = layout.origin.map(|v| v.floor() - pad);
        let inset = [layout.origin[0] - start[0], layout.origin[1] - start[1]];
        let frame_size = [0, 1].map(|i| (inset[i] + layout.size[i]).ceil() + pad);
        let limit = 8192.0;
        if frame_size.iter().any(|v| *v > limit) {
            self.skip(layer, "box is too large to draw");
            return Ok(None);
        }
        let region = content::Region {
            size: (frame_size[0] as u32, frame_size[1] as u32),
            inset,
            box_size: layout.size,
            css_size: layout.css_size,
        };

        let mut masks = self.masks(layer);
        let Some(content) = content::draw(self, layer, &styles, region, &mut masks)? else {
            return Ok(None);
        };

        // Only layer effects need the CPU. Without them the CSS filters, a dip and the masks run on the GPU.
        let source = if effects.is_empty() {
            let mut image = match content {
                content::Content::Pixels(buffer) => self.gpu.upload(&buffer.to_frame())?,
                content::Content::Image(image) => image,
            };
            let mut plain = Vec::new();
            for f in &filters {
                match f {
                    css::ElementFilter::Plain(f) => plain.push(*f),
                    css::ElementFilter::Shadow(s) => {
                        image = self.gpu.filters_within(&image, &plain, px)?;
                        plain.clear();
                        image = self.gpu.shadow_within(&image, s.offset.map(|v| v * px), s.blur * px, s.colour)?;
                    }
                }
            }
            plain.extend(dip.map(|d| style::Filter::Brightness(d.brightness)));
            image = self.gpu.filters_within(&image, &plain, px)?;
            match self.gpu.mask_cover(&masks, layout.size, inset, region.size)? {
                Some(cover) => self.gpu.covered(&image, &cover)?,
                None => image,
            }
        } else {
            let mut buffer = match content {
                content::Content::Pixels(buffer) => buffer,
                content::Content::Image(image) => Buffer::from_frame(&self.gpu.download(&image)?),
            };
            let at = layer_fx::Frame {
                origin: inset,
                size: layout.size,
                px,
                time: self.t,
            };
            let shape = content::outline(self, layer, &styles, layout.css_size);
            let unknown = layer_fx::apply_stack(&mut buffer, &effects, at, shape, |buffer| {
                for f in filters {
                    match f {
                        css::ElementFilter::Plain(f) => buffer.filter(f, px),
                        css::ElementFilter::Shadow(s) => buffer.drop_shadow(s.offset[0] * px, s.offset[1] * px, s.blur * px, s.colour),
                    }
                }
            });
            for id in unknown {
                self.skip(layer, &format!("layer effect {id}"));
            }
            if let Some(d) = dip {
                buffer.filter(style::Filter::Brightness(d.brightness), px);
            }
            if let Some(cover) = mask::coverage_in(&masks, layout.size, inset, region.size.0, region.size.1) {
                for (c, m) in buffer.data.iter_mut().zip(cover) {
                    *c = c.map(|v| v * m.clamp(0.0, 1.0));
                }
            }
            self.gpu.upload(&buffer.to_frame())?
        };

        let element = style::Style {
            opacity: Some(layout.opacity),
            transform: layout.transform,
            origin: layout.pivot,
            ..Default::default()
        };
        let place = Placement {
            size: layout.size,
            inset,
            at: layout.origin,
        };
        let cover = self.matte(layer, depth)?;
        if let Some(canvas) = onto {
            if cover.is_none() && self.blend_mode(layer) == "normal" {
                self.gpu.place_over(&source, &element, px, place, canvas)?;
                return Ok(None);
            }
        }
        let mut drawn = self.gpu.place_image(&source, &element, px, place, self.size)?;
        if let Some(cover) = cover {
            let cover = self.gpu.upload_cover(&cover, self.size)?;
            drawn = self.gpu.covered(&drawn, &cover)?;
        }
        Ok(Some(drawn))
    }

    /// The blend mode at the current time: keyed modes step, otherwise the layer's own.
    fn blend_mode(&mut self, layer: &Layer) -> String {
        let keyed = sample::track(layer, "blend").and_then(|keys| {
            let at = self.t + 0.5 / 30.0;
            let key = keys.iter().take_while(|k| sample::number(&k.time) <= at).last();
            key.or(keys.first()).and_then(|k| k.extra.get("m")?.as_str()).map(String::from)
        });
        let template = layer.extra.get("blend").and_then(|b| {
            let keys = b["k"].as_array()?;
            let at = self.t + 0.5 / 30.0;
            let key = keys.iter().take_while(|k| k["t"].as_f64().is_some_and(|t| t <= at)).last();
            key.or(keys.first())?["m"].as_str().map(String::from)
        });
        let mode = keyed
            .or(template)
            .or_else(|| self.project.blend(&layer.id).ok().flatten())
            .unwrap_or_default();
        if mode.is_empty() || mode == "pass-through" {
            "normal".into()
        } else if crate::blend::MODES.contains(&mode.as_str()) {
            mode
        } else {
            self.skip(layer, &format!("blend mode {mode}"));
            "normal".into()
        }
    }

    fn masks(&mut self, layer: &Layer) -> Vec<mask::Mask> {
        let list = match self.project.format {
            Format::Template => layer.extra.get("masks").cloned(),
            Format::Project => self.data_json(layer, "mfMasks"),
        };
        let Some(Value::Array(mut list)) = list else {
            return Vec::new();
        };
        for m in &mut list {
            let Some(u) = m["u"].as_str().map(String::from) else { continue };
            for prop in ["o", "f", "e"] {
                if let Some(v) = sample::value(layer, &format!("mk:{u}:{prop}"), self.t, self.wrap) {
                    m[prop] = v.into();
                }
            }
            let shape = sample::track(layer, &format!("mk:{u}:path")).and_then(|k| sample::span(k, self.t, self.wrap));
            if let Some((a, b, at)) = shape {
                if let Some(points) = blend_shapes(a.extra.get("shape"), b.extra.get("shape"), at) {
                    m["pts"] = points;
                }
            }
        }
        let mut masks = mask::parse(&Value::Array(list));
        for m in &mut masks {
            m.feather *= self.px;
            m.expansion *= self.px;
        }
        masks
    }

    /// The background, and whether every pixel of it is opaque.
    fn background(&mut self) -> Result<(Image, bool), String> {
        let bg = match self.project.format {
            Format::Template => self.project.rest.get("bg"),
            Format::Project => self.doc().and_then(|d| d.get("bg")),
        };
        let (w, h) = self.size;
        match bg.and_then(|b| b["mode"].as_str()) {
            None | Some("transparent") => {}
            Some("solid") => {
                let c = css::colour(bg.and_then(|b| b["color"].as_str()).unwrap_or(""))?;
                let mut pixel = Buffer::new(1, 1);
                pixel.data[0] = crate::buffer::premultiply(c);
                let rgba = pixel.to_frame().rgba;
                return Ok((self.gpu.cleared(w, h, [rgba[0], rgba[1], rgba[2], rgba[3]])?, rgba[3] == 255));
            }
            Some("gradient") => {
                let bg = bg.ok_or("no background")?;
                let mut stops = Vec::new();
                for s in bg["stops"].as_array().into_iter().flatten().take(8) {
                    let colour = css::colour(s["color"].as_str().unwrap_or(""))?;
                    stops.push((s["pos"].as_f64().unwrap_or(0.0) / 100.0, colour));
                }
                stops.sort_by(|a, b| a.0.total_cmp(&b.0));
                let opaque = stops.iter().all(|s| s.1[3] >= 1.0);
                if stops.is_empty() {
                    return Err("gradient background without stops".into());
                }
                let gradient = css::Gradient {
                    corner: None,
                    radial: false,
                    ellipse: false,
                    angle: bg["angle"].as_f64().unwrap_or(180.0),
                    stops,
                };
                // Working out a gradient takes a whole canvas of CPU time, so the last one is kept and copied.
                let key = format!("{w}x{h} {} {:?}", gradient.angle, gradient.stops);
                let image = self.gpu.kept(&key, || {
                    let out = Buffer::new(w as usize, h as usize).generate(|x, y| {
                        crate::buffer::premultiply(gradient.at(x as f64 + 0.5, y as f64 + 0.5, f64::from(w), f64::from(h)))
                    });
                    Ok(out.to_frame())
                })?;
                return Ok((image, opaque));
            }
            Some(other) => {
                self.skipped.insert(format!("background: {other}"));
            }
        }
        Ok((self.gpu.cleared(w, h, [0; 4])?, false))
    }

    /// Project-wide features that change the picture and are not drawn.
    fn report_unported(&mut self) {
        let Some(doc) = self.doc() else { return };
        if doc["p1"]["mc"]["angles"].as_array().is_some_and(|a| !a.is_empty()) {
            self.skipped.insert("multicam switching".into());
        }
        if doc["state"]["k"]["comps"].as_object().is_some_and(|c| !c.is_empty()) {
            self.skipped
                .insert("compositions (their layers are drawn without the composition's own settings)".into());
        }
        if doc["m3on"].as_bool() == Some(true) || doc["m3on"].as_f64() == Some(1.0) {
            self.skipped.insert("3D scene (Phase 9)".into());
        }
    }
}

#[derive(Debug, Clone)]
struct Layout {
    /// Top left corner and size of the box in output pixels.
    origin: [f64; 2],
    size: [f64; 2],
    css_size: [f64; 2],
    transform: Vec<style::Transform>,
    /// Transform origin in percent of the box.
    pivot: Option<[f64; 2]>,
    opacity: f64,
}

/// Template effects keep their tracks with them: `keys: {param: [[t, value, ease]]}`.
fn template_effect_keys(keys: Option<&Value>, t: f64, wrap: Wrap, values: &mut serde_json::Map<String, Value>) {
    for (param, list) in keys.and_then(Value::as_object).into_iter().flatten() {
        let track: Vec<mx_model::Key> = list
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|k| {
                let number = |v: &Value| v.as_number().cloned();
                Some(mx_model::Key {
                    time: number(&k[0])?,
                    value: number(&k[1])?,
                    ease: k[2].as_str().map(String::from),
                    extra: Default::default(),
                })
            })
            .collect();
        if let Some((a, b, u)) = sample::span(&track, t, wrap) {
            let (from, to) = (sample::number(&a.value), sample::number(&b.value));
            values.insert(param.clone(), (from + (to - from) * u).into());
        }
    }
}

/// Mask path keys morph point by point when the two shapes have the same number of points.
fn blend_shapes(a: Option<&Value>, b: Option<&Value>, u: f64) -> Option<Value> {
    let (a, b) = (a?.as_array()?, b?.as_array()?);
    if a.len() != b.len() {
        return Some(Value::Array(a.clone()));
    }
    Some(Value::Array(
        a.iter()
            .zip(b)
            .map(|(p, q)| {
                let p = p.as_array().into_iter().flatten();
                p.enumerate()
                    .map(|(i, v)| {
                        let from = v.as_f64().unwrap_or(0.0);
                        let to = q[i].as_f64().unwrap_or(from);
                        Value::from(from + (to - from) * u)
                    })
                    .collect()
            })
            .collect(),
    ))
}

impl Gpu {
    /// The frame of `project` at `t` seconds, `width` x `height` pixels, with straight alpha.
    pub fn render(
        &self,
        project: &Project,
        t: f64,
        width: u32,
        height: u32,
        options: Options,
        media: &dyn MediaSource,
    ) -> Result<Rendered, String> {
        let (picture, skipped) = self.draw(project, t, width, height, options, media)?;
        Ok(Rendered {
            frame: self.read(&picture)?,
            skipped,
        })
    }

    /// [`Gpu::render`] without waiting for the pixels: the frame stays on the GPU, to be shown with
    /// [`Gpu::show`]. Also returns what was not drawn.
    pub fn draw(
        &self,
        project: &Project,
        t: f64,
        width: u32,
        height: u32,
        options: Options,
        media: &dyn MediaSource,
    ) -> Result<(Picture, Vec<String>), String> {
        if width == 0 || height == 0 || width > 8192 || height > 8192 || !t.is_finite() {
            return Err("unsupported frame size or time".into());
        }
        let board = artboard(project);
        let mut scene = Scene {
            gpu: self,
            project,
            media,
            t,
            wrap: options.wrap,
            size: (width, height),
            board,
            px: f64::from(width) / board[0],
            clips: time::clips(project),
            dips: BTreeMap::new(),
            skipped: BTreeSet::new(),
        };
        let mut order: Vec<(&Layer, i64)> = Vec::new();
        for layer in &project.layers {
            let styles = project.style(&layer.id).map_err(|e| e.to_string())?;
            let z = styles.get("z-index").and_then(|z| z.parse().ok()).unwrap_or(0);
            order.push((layer, z));
        }
        order.sort_by_key(|l| l.1);
        let order: Vec<&Layer> = order.into_iter().map(|l| l.0).collect();
        scene.dips = time::dips(&order, &scene.clips, t);
        scene.report_unported();

        let (mut canvas, mut opaque) = scene.background()?;
        let seed = (t * 30.0).round().max(0.0) as u32;
        for layer in &order {
            let styles = project.style(&layer.id).map_err(|e| e.to_string())?;
            if scene.hidden(layer, &styles) || scene.hides_as_matte(layer) {
                continue;
            }
            if let Some(unported) = content::unported(&scene, layer) {
                if scene.visible_now(layer) {
                    scene.skip(layer, unported);
                }
                continue;
            }
            let Some(drawn) = scene.draw(layer, 0, opaque.then_some(&canvas))? else {
                continue;
            };
            let mode = scene.blend_mode(layer);
            let mixed = self.blend_images(&mode, &canvas, &drawn, seed)?;
            canvas = self.run(include_str!("unpremultiply.wgsl"), width, height, &[&mixed], &[&[1.0]])?;
            // These four cut the canvas below; every other mode leaves an opaque canvas opaque.
            opaque &= !(mode.starts_with("stencil") || mode.starts_with("silhouette"));
        }
        Ok((Picture(canvas), scene.skipped.into_iter().collect()))
    }
}
