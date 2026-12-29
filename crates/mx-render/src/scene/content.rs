//! What is inside a layer's box: a painted shape, a path, or a media picture with its grade and video effects.

use super::{boxes, time, Scene};
use crate::buffer::{over, premultiply, Buffer};
use crate::pass::Image;
use crate::rects::{Rect, Style as Paint};
use crate::{css, layer_fx, mask, path, style, Frame, Part};
use mx_color::cube::Lut;
use mx_color::grade::{Settings, Timeline};
use mx_model::{Format, Layer};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

type Styles = BTreeMap<String, String>;

/// The padded frame a layer is drawn in. Lengths are output pixels unless named otherwise.
#[derive(Debug, Clone, Copy)]
pub(super) struct Region {
    pub size: (u32, u32),
    /// Where the box starts inside the frame.
    pub inset: [f64; 2],
    pub box_size: [f64; 2],
    pub css_size: [f64; 2],
}

/// A layer's content, premultiplied on the CPU or with straight alpha on the GPU.
pub(super) enum Content {
    Pixels(Buffer),
    Image(Image),
}

/// Layer types that later phases draw.
pub(super) fn unported(scene: &Scene, layer: &Layer) -> Option<&'static str> {
    let three_d = match scene.project.format {
        Format::Template => layer.extra.contains_key("m3"),
        Format::Project => layer
            .extra
            .get("data")
            .is_some_and(|d| ["m3d", "m3cam", "m3light"].iter().any(|k| d.get(k).is_some())),
    };
    if three_d {
        return Some("3D (Phase 9)");
    }
    match layer.kind.as_deref() {
        Some("text") => Some("text (Phase 6)"),
        Some("button" | "icon") => Some("buttons and icons need text drawing (Phase 6)"),
        Some("model3d") => Some("3D (Phase 9)"),
        Some("group" | "comp") => Some("group or composition"),
        Some("fx") => Some("effect layer"),
        _ => None,
    }
}

/// Stroke of a shape path: width in CSS pixels, dash kind and colour.
struct Line {
    width: f64,
    dash: Option<[f64; 2]>,
    round: bool,
    colour: css::Rgba,
}

struct PathShape {
    d: String,
    even_odd: bool,
    fill: Option<String>,
    line: Option<Line>,
}

/// An attribute of the first tag after `class` in the layer's markup.
fn markup(html: &str, class: &str, attribute: &str) -> Option<String> {
    let at = html.find(class)?;
    let rest = &html[at..];
    let from = if class == "mf-shape-stroke" { rest.find("<path")? } else { 0 };
    let tag = &rest[from..from + rest[from..].find('>')?];
    let start = tag.find(&format!(" {attribute}=\""))? + attribute.len() + 3;
    Some(tag[start..start + tag[start..].find('"')?].replace("&quot;", "\""))
}

fn path_shape(scene: &Scene, layer: &Layer, styles: &Styles) -> Result<Option<PathShape>, String> {
    if scene.project.format == Format::Template {
        let Some(d) = layer.extra.get("path").and_then(Value::as_str) else {
            return Ok(None);
        };
        let line = match layer.extra.get("stroke").filter(|s| s.is_object()) {
            Some(s) => {
                let width = s["width"].as_f64().unwrap_or(0.0);
                let kind = s["style"].as_str().unwrap_or("solid");
                (width > 0.0 && kind != "none").then(|| -> Result<Line, String> {
                    Ok(Line {
                        width,
                        dash: match kind {
                            "dashed" => Some([3.0 * width, 2.0 * width]),
                            "dotted" => Some([0.01, 2.0 * width]),
                            _ => None,
                        },
                        round: kind == "dotted",
                        colour: css::colour(s["color"].as_str().unwrap_or("#000000"))?,
                    })
                })
            }
            None => None,
        };
        return Ok(Some(PathShape {
            d: d.into(),
            even_odd: layer.extra.get("rule").and_then(Value::as_str) != Some("nonzero"),
            fill: background(layer, styles),
            line: line.transpose()?,
        }));
    }
    let Some(d) = scene.data(layer, "mfPath") else {
        return Ok(None);
    };
    let html = layer.extra.get("html").and_then(Value::as_str).unwrap_or("");
    let fill_style = markup(html, "mf-shape-fill", "style").unwrap_or_default();
    let fill = fill_style.split(';').find_map(|decl| {
        let (name, value) = decl.split_once(':')?;
        matches!(name.trim(), "background" | "background-color" | "background-image").then(|| value.trim().to_string())
    });
    let get = |a: &str| markup(html, "mf-shape-stroke", a);
    let width = get("stroke-width").and_then(|w| css::px(&w)).unwrap_or(0.0);
    let line = match get("stroke").filter(|s| s != "none" && width > 0.0) {
        Some(colour) => {
            let dash = get("stroke-dasharray").and_then(|d| {
                let v: Vec<f64> = d.split([' ', ',']).filter_map(css::px).collect();
                v.first().map(|a| [*a, v.get(1).copied().unwrap_or(*a)])
            });
            Some(Line {
                width,
                dash,
                round: get("stroke-linecap").as_deref() == Some("round"),
                colour: css::colour(&colour)?,
            })
        }
        None => None,
    };
    let open = scene.data(layer, "mfOpen").is_some_and(|v| v != "0");
    Ok(Some(PathShape {
        d,
        even_odd: scene.data(layer, "mfRule").as_deref() != Some("nonzero"),
        fill: if open { None } else { fill },
        line,
    }))
}

/// The box's fill: a gradient or colour as CSS text.
fn background(layer: &Layer, styles: &Styles) -> Option<String> {
    let get = |k: &str| styles.get(k).filter(|v| !v.is_empty() && *v != "none").cloned();
    get("background-image")
        .filter(|v| v.contains("gradient("))
        .or_else(|| get("background"))
        .or_else(|| get("background-color"))
        // The editor has no triangle: it draws its default rounded square in its default blue.
        .or_else(|| (layer.kind.as_deref() == Some("triangle") && !styles.contains_key("background")).then(|| "#a5d8ff".into()))
}

fn border(styles: &Styles) -> Result<Option<(f64, css::Rgba)>, String> {
    let get = |k: &str| styles.get(k).map(String::as_str);
    let (width, kind, colour) = match get("border") {
        Some("none") => return Ok(None),
        Some(short) => {
            let mut parts = css::words(short).into_iter();
            let width = parts.next().and_then(css::px);
            let kind = parts.next().map(String::from);
            (width, kind, parts.next().map(String::from))
        }
        None => (
            get("border-top-width").or(get("border-width")).and_then(css::px),
            get("border-top-style").or(get("border-style")).map(String::from),
            get("border-top-color").or(get("border-color")).map(String::from),
        ),
    };
    match (width, kind.as_deref()) {
        (Some(w), Some("solid" | "dashed" | "dotted" | "double")) if w > 0.0 => {
            Ok(Some((w, css::colour(colour.as_deref().unwrap_or("black"))?)))
        }
        _ => Ok(None),
    }
}

/// Corner radii in CSS pixels (top left, top right, bottom right, bottom left), or an ellipse.
fn radii(layer: &Layer, styles: &Styles, size: [f64; 2]) -> ([f64; 4], bool) {
    let short = size[0].min(size[1]);
    let text = styles.get("border-radius").cloned().unwrap_or_else(|| {
        let corners = ["top-left", "top-right", "bottom-right", "bottom-left"];
        let found: Vec<Option<&String>> = corners.iter().map(|c| styles.get(&format!("border-{c}-radius"))).collect();
        if found.iter().all(Option::is_none) {
            // Templates leave the defaults of the editor's elements out.
            return match layer.kind.as_deref() {
                Some("triangle") => "16px".into(),
                Some("circle") => "50%".into(),
                _ => "0px".into(),
            };
        }
        found
            .iter()
            .map(|v| v.and_then(|v| css::words(v).first().copied()).unwrap_or("0px"))
            .collect::<Vec<_>>()
            .join(" ")
    });
    let parts = css::words(&text);
    if parts.first() == Some(&"50%") && parts.iter().all(|p| *p == "50%") {
        return ([short / 2.0; 4], true);
    }
    let v: Vec<f64> = parts.iter().map(|p| css::length(p, short).unwrap_or(0.0).max(0.0)).collect();
    let four = match v[..] {
        [a] => [a; 4],
        [a, b] => [a, b, a, b],
        [a, b, c] => [a, b, c, b],
        [a, b, c, d, ..] => [a, b, c, d],
        [] => [0.0; 4],
    };
    // CSS shrinks radii that do not fit.
    let fit = [
        size[0] / (four[0] + four[1]),
        size[0] / (four[3] + four[2]),
        size[1] / (four[0] + four[3]),
        size[1] / (four[1] + four[2]),
    ]
    .into_iter()
    .fold(1.0f64, f64::min);
    (
        four.map(|r| r * fit),
        layer.kind.as_deref() == Some("circle") && !styles.contains_key("border-radius"),
    )
}

/// How far the content itself paints outside the box, in CSS pixels.
pub(super) fn overflow(scene: &Scene, layer: &Layer, styles: &Styles) -> f64 {
    let shadow = shadows(styles)
        .unwrap_or_default()
        .iter()
        .filter(|s| !s.inset)
        .map(|s| s.shadow.offset[0].abs().max(s.shadow.offset[1].abs()) + 1.5 * s.shadow.blur + s.spread.max(0.0))
        .fold(0.0, f64::max);
    let stroke = path_shape(scene, layer, styles)
        .ok()
        .flatten()
        .and_then(|p| p.line)
        .map_or(0.0, |l| l.width);
    shadow.max(stroke)
}

/// Draws the content, with transition and rounded clip, the size of the region.
/// `None` if there is nothing to show.
pub(super) fn draw(
    scene: &mut Scene,
    layer: &Layer,
    styles: &Styles,
    region: Region,
    masks: &mut Vec<mask::Mask>,
) -> Result<Option<Content>, String> {
    if layer.extra.contains_key("media") {
        return Ok(media(scene, layer, styles, region, masks)?.map(Content::Image));
    }
    let shape = match path_shape(scene, layer, styles) {
        Ok(shape) => shape,
        Err(e) => {
            scene.skip(layer, &e);
            return Ok(None);
        }
    };
    let shadows = shadows(styles).unwrap_or_else(|e| {
        scene.skip(layer, &e);
        Vec::new()
    });
    if let Some(shape) = shape {
        return match draw_path(&shape, region, scene.px) {
            Ok(mut buffer) => {
                // The element's box casts the shadows; the path paints over them.
                let (corners, ellipse) = radii(layer, styles, region.css_size);
                let outline = border_box(region, corners.map(|r| r * scene.px), ellipse);
                let mut under = Buffer::new(buffer.width, buffer.height);
                boxes::outer_shadows(&mut under, outline, &shadows, scene.px);
                boxes::inset_shadows(&mut under, outline, &shadows, scene.px);
                for (c, u) in buffer.data.iter_mut().zip(under.data) {
                    *c = over(*c, u);
                }
                Ok(Some(Content::Pixels(buffer)))
            }
            Err(e) => {
                scene.skip(layer, &e);
                Ok(None)
            }
        };
    }
    draw_box(scene, layer, styles, region, shadows)
}

fn paint_of(fill: &str, region: Region) -> Result<Box<dyn Fn(usize, usize) -> css::Rgba>, String> {
    if fill.contains("gradient(") {
        let gradient = css::gradient(fill)?;
        let [w, h] = region.box_size;
        let inset = region.inset;
        Ok(Box::new(move |x, y| {
            gradient.at(x as f64 + 0.5 - inset[0], y as f64 + 0.5 - inset[1], w, h)
        }))
    } else {
        let colour = css::colour(fill)?;
        Ok(Box::new(move |_, _| colour))
    }
}

fn draw_path(shape: &PathShape, region: Region, px: f64) -> Result<Buffer, String> {
    let mut shapes = path::parse(&shape.d)?;
    for s in &mut shapes {
        for p in &mut s.points {
            *p = [0, 1].map(|i| p[i] / 100.0 * region.box_size[i] + region.inset[i]);
        }
    }
    let (w, h) = (region.size.0 as usize, region.size.1 as usize);
    let mut out = Buffer::new(w, h);
    if let Some(fill) = shape.fill.as_deref().filter(|f| *f != "none") {
        let paint = paint_of(fill, region)?;
        let cover = path::fill(&shapes, w, h, shape.even_odd);
        for (i, (c, k)) in out.data.iter_mut().zip(cover).enumerate() {
            let mut colour = paint(i % w, i / w);
            colour[3] *= k.min(1.0);
            *c = premultiply(colour);
        }
    }
    if let Some(line) = &shape.line {
        let stroke = path::Stroke {
            width: line.width * px,
            dash: line.dash.map(|d| d.map(|v| v * px)),
            round_caps: line.round,
        };
        for (c, k) in out.data.iter_mut().zip(path::stroke(&shapes, &stroke, w, h)) {
            let mut colour = line.colour;
            colour[3] *= k;
            *c = over(premultiply(colour), *c);
        }
    }
    Ok(out)
}

/// A rectangle, ellipse or rounded box, painted by the same shader as the reference frames are checked with.
fn draw_box(
    scene: &mut Scene,
    layer: &Layer,
    styles: &Styles,
    region: Region,
    mut shadows: Vec<css::BoxShadow>,
) -> Result<Option<Content>, String> {
    let px = scene.px;
    let background = background(layer, styles);
    let mut paint = Paint::default();
    let (corners, ellipse) = radii(layer, styles, region.css_size);
    paint.radii = corners.map(|r| (r * px) as f32);
    paint.ellipse = ellipse;
    let mut colour = [0.0; 4];
    if let Some(fill) = &background {
        if fill.contains("gradient(") {
            match css::gradient(fill) {
                Ok(g) => {
                    if g.stops.len() > 8 {
                        scene.skip(layer, "gradient stops after the eighth");
                    }
                    paint.gradient = if g.ellipse {
                        3
                    } else if g.radial {
                        2
                    } else {
                        1
                    };
                    paint.angle = g.angle_in(region.box_size[0], region.box_size[1]).to_radians() as f32;
                    let stop = |i: usize| g.stops[i.min(g.stops.len() - 1)];
                    (colour, paint.color1, paint.color2) = (stop(0).1, stop(1).1, stop(2).1);
                    paint.stops = [0, 1, 2].map(|i| stop(i).0 as f32);
                    paint.more_colors = std::array::from_fn(|i| stop(i + 3).1);
                    paint.more_stops = std::array::from_fn(|i| stop(i + 3).0 as f32);
                }
                Err(e) => scene.skip(layer, &e),
            }
        } else {
            match css::colour(fill) {
                Ok(c) => colour = c,
                Err(e) => scene.skip(layer, &e),
            }
        }
    }
    // The shader paints the topmost outer shadow, unless it spreads.
    if let Some(i) = shadows.iter().position(|s| !s.inset).filter(|i| shadows[*i].spread == 0.0) {
        let s = shadows.remove(i).shadow;
        paint.shadow = [s.offset[0] * px, s.offset[1] * px, s.blur * px / 2.0].map(|v| v as f32);
        paint.shadow_color = s.colour;
    }
    let mut drawn_border = None;
    let mut border_width = 0.0;
    match border(styles) {
        Ok(Some((width, c))) => {
            // Chromium snaps border widths down to whole CSS pixels before scaling.
            border_width = width.floor().max(1.0) * px;
            paint.border = border_width as f32;
            match line_kind(styles) {
                // Painted afterwards; the fill still starts inside the border.
                Some(kind) => drawn_border = Some((kind, c)),
                None => paint.border_color = c,
            }
        }
        Ok(None) => {}
        Err(e) => scene.skip(layer, &e),
    }
    let half = region.box_size.map(|v| v / 2.0);
    let rect = Rect {
        center: [0, 1].map(|i| (region.inset[i] + half[i]) as f32),
        half: half.map(|v| v as f32),
        radians: 0.0,
        color: colour,
        style: paint,
    };
    let drawn = scene.gpu.rects_image(region.size.0, region.size.1, &[rect])?;
    // With nothing left for the CPU to add, the shape stays on the GPU.
    if shadows.is_empty() && drawn_border.is_none() {
        let (w, h) = region.size;
        let straight = scene.gpu.run(include_str!("../unpremultiply.wgsl"), w, h, &[&drawn], &[&[1.0]])?;
        return Ok(Some(Content::Image(straight)));
    }
    let drawn = scene.gpu.download(&drawn)?;
    // The shader's output is already premultiplied.
    let mut out = Buffer {
        width: region.size.0 as usize,
        height: region.size.1 as usize,
        data: drawn
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| [p[0], p[1], p[2], p[3]].map(|v| f32::from(v) / 255.0))
            .collect(),
    };
    let outline = border_box(region, corners.map(|r| r * px), ellipse);
    if shadows.iter().any(|s| !s.inset) {
        let mut under = Buffer::new(out.width, out.height);
        boxes::outer_shadows(&mut under, outline, &shadows, px);
        for (c, u) in out.data.iter_mut().zip(under.data) {
            *c = over(*c, u);
        }
    }
    boxes::inset_shadows(&mut out, outline.shrink(border_width), &shadows, px);
    if let Some((kind, colour)) = drawn_border {
        let cover = boxes::border(outline, border_width, kind, px, (out.width, out.height));
        for (c, k) in out.data.iter_mut().zip(cover) {
            let mut top = colour;
            top[3] *= k;
            *c = over(premultiply(top), *c);
        }
    }
    Ok(Some(Content::Pixels(out)))
}

/// `object-fit` and `object-position`: scale from picture to box and the picture's top left corner.
fn fit(mode: &str, picture: [f64; 2], boxed: [f64; 2], position: [f64; 2], px: f64) -> ([f64; 2], [f64; 2]) {
    let each = [boxed[0] / picture[0], boxed[1] / picture[1]];
    let contain = each[0].min(each[1]);
    let scale = match mode {
        "fill" => each,
        "cover" => [each[0].max(each[1]); 2],
        "none" => [px; 2],
        "scale-down" => [contain.min(px); 2],
        _ => [contain; 2],
    };
    let at = [0, 1].map(|i| (boxed[i] - picture[i] * scale[i]) * position[i] / 100.0);
    (scale, at)
}

/// Whether some effect of the stack is limited to the clip's own mask.
fn uses_layer_mask(stack: &Value) -> bool {
    stack["fx"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|e| e["m"]["t"].as_f64() == Some(4.0) && e["on"].as_f64() != Some(0.0) && e["on"].as_bool() != Some(false))
}

/// The clip's grade passes.
fn grade(scene: &mut Scene, layer: &Layer, data: Option<&Value>, picture: Image) -> Result<Image, String> {
    let colour = scene.doc().map(|d| &d["p1"]["color"]);
    let text = data.and_then(|d| d["vGrade"].as_str()).filter(|s| !s.is_empty());
    let stored: Option<Value> = match text {
        Some(s) => serde_json::from_str(s).ok(),
        None => colour.and_then(|c| c["grades"].get(&layer.id.0)).cloned(),
    };
    let timeline: Timeline = match colour.map(|c| &c["cm"]).filter(|c| c.is_object()) {
        Some(cm) => match serde_json::from_value(cm.clone()) {
            Ok(t) => t,
            Err(e) => {
                scene.skip(layer, &format!("colour management: {e}"));
                Timeline::default()
            }
        },
        // A project that saved no colour data opens with the editor's defaults.
        None if colour.is_none_or(Value::is_null) => Timeline::default(),
        // Projects from before colour management grade on the display values.
        None => {
            let legacy = colour
                .and_then(|c| c["grades"].as_object())
                .is_some_and(|g| g.values().any(|g| g.get("space").is_some()));
            Timeline {
                ws: "display".into(),
                out: if legacy { "srgb" } else { "rec709" }.into(),
                ..Timeline::default()
            }
        }
    };
    let settings = match &stored {
        Some(v) => match serde_json::from_value::<Settings>(v.clone()) {
            Ok(s) => s,
            Err(e) => {
                scene.skip(layer, &format!("grade: {e}"));
                return Ok(picture);
            }
        },
        // An input space set for the whole project applies to ungraded clips too.
        None if timeline.dcs != "auto" => serde_json::from_str("{}").map_err(|e| e.to_string())?,
        None => return Ok(picture),
    };
    let mut luts: HashMap<String, Lut> = HashMap::new();
    for packed in colour.and_then(|c| c["luts"].as_object()).into_iter().flat_map(|l| l.values()) {
        match mx_color::project::unpack_lut(packed) {
            Ok((id, lut)) => {
                luts.insert(id, lut);
            }
            Err(e) => scene.skip(layer, &format!("LUT: {e}")),
        }
    }
    let (nodes, missing) = match mx_color::project::build_nodes(&settings, &timeline, &luts) {
        Ok(v) => v,
        Err(e) => {
            scene.skip(layer, &format!("grade: {e}"));
            return Ok(picture);
        }
    };
    for id in missing {
        scene.skip(layer, &format!("LUT {id} is not stored in the project"));
    }
    let mut current = picture;
    for node in nodes {
        current = scene.gpu.grade_image(&current, &node)?;
    }
    Ok(current)
}

/// Halves a picture until the GPU can hold it.
fn shrink_to(mut picture: Frame, limit: u32) -> Frame {
    while picture.width.max(picture.height) > limit {
        let (w, h) = (picture.width as usize, picture.height as usize);
        let source = Buffer::from_frame(&picture);
        let mut half = Buffer::new(w.div_ceil(2), h.div_ceil(2));
        for y in 0..half.height {
            for x in 0..half.width {
                let at = |dx: usize, dy: usize| source.data[(2 * y + dy).min(h - 1) * w + (2 * x + dx).min(w - 1)];
                let four = [at(0, 0), at(1, 0), at(0, 1), at(1, 1)];
                half.data[y * half.width + x] = std::array::from_fn(|i| four.iter().map(|c| c[i]).sum::<f32>() / 4.0);
            }
        }
        picture = half.to_frame();
    }
    picture
}

fn media(scene: &mut Scene, layer: &Layer, styles: &Styles, region: Region, masks: &mut Vec<mask::Mask>) -> Result<Option<Image>, String> {
    let entry = &layer.extra["media"];
    let kind = entry["kind"].as_str().unwrap_or("");
    if kind == "audio" {
        return Ok(None);
    }
    let data = entry.get("data");
    let clip = scene.clips.get(&layer.id).copied();
    // Only a matte source is drawn outside its clip. It holds the frame of the nearer end.
    let shown = clip.map_or(scene.t, |c| {
        if scene.t > c.end + 1e-3 {
            c.end - 0.001
        } else if scene.t < c.start - 1e-3 {
            c.start
        } else {
            scene.t
        }
    });
    let at = time::source_time(data, clip, shown, scene.media.duration(&layer.id));
    let Some(picture) = scene.media.frame(&layer.id, at)? else {
        let why = if kind == "video" {
            "no decoder supplied for this video"
        } else {
            "no picture for this clip"
        };
        scene.skip(layer, why);
        return Ok(None);
    };
    if picture.width == 0 || picture.height == 0 || picture.rgba.len() != picture.width as usize * picture.height as usize * 4 {
        return Err("media frame data does not match its size".into());
    }

    let props = scene
        .data_json(layer, if kind == "video" { "vidProps" } else { "imgProps" })
        .unwrap_or(Value::Null);
    let number = |k: &str, d: f64| time::number(Some(&props), k).unwrap_or(d);
    let flag = |k: &str| props[k].as_bool() == Some(true);
    let mode = props["fit"]
        .as_str()
        .or(styles.get("object-fit").map(String::as_str))
        .unwrap_or("contain");
    let px = scene.px;
    let (w, h) = scene.media.natural_size(&layer.id).unwrap_or((picture.width, picture.height));
    let size = [f64::from(w), f64::from(h)];
    let (scale, offset) = fit(mode, size, region.box_size, [number("px", 50.0), number("py", 50.0)], px);
    let picture = shrink_to(picture, scene.gpu.max_side());
    // Picture pixels to stored pixels; 1 unless the picture was too large for the GPU.
    let stored = [f64::from(picture.width) / size[0], f64::from(picture.height) / size[1]];
    let mut picture = scene.gpu.upload(&picture)?;

    let stack = data
        .and_then(|d| d.get("vFx"))
        .filter(|v| v.as_str().is_none_or(|s| !s.is_empty()))
        .or_else(|| scene.doc().and_then(|d| d["p1"]["fx"]["stacks"].get(&layer.id.0)))
        .and_then(|v| match v.as_str() {
            Some(s) => serde_json::from_str::<Value>(s).ok(),
            None => Some(v.clone()),
        });
    let mut layer_mask = None;
    if let Some(stack) = &stack {
        if stack["stab"]["on"].as_f64().is_some_and(|v| v != 0.0) || stack["stab"]["on"].as_bool() == Some(true) {
            scene.skip(layer, "stabiliser (needs the tracker, Phase 8)");
        }
        if uses_layer_mask(stack) {
            // The clip's masks become the effect's region, measured on the picture, and no longer cut the layer.
            let own = std::mem::take(masks);
            let scale = [0, 1].map(|i| scale[i] / stored[i]);
            let in_picture: Vec<mask::Mask> = own
                .into_iter()
                .map(|mut m| {
                    m.feather /= scale[0];
                    m.expansion /= scale[0];
                    m
                })
                .collect();
            let boxed = [0, 1].map(|i| region.box_size[i] / scale[i]);
            let from = [0, 1].map(|i| -offset[i] / scale[i]);
            if let Some(cover) = mask::coverage_in(&in_picture, boxed, from, picture.width, picture.height) {
                layer_mask = Some(
                    scene.gpu.upload(&Frame {
                        width: picture.width,
                        height: picture.height,
                        rgba: cover
                            .iter()
                            .flat_map(|c| [255, 255, 255, (c.clamp(0.0, 1.0) * 255.0).round() as u8])
                            .collect(),
                    })?,
                );
            }
        }
        picture = scene.gpu.video_effects_image(&picture, stack, at, Part::Key, layer_mask.as_ref())?;
    }
    // The editor grades video clips only, so a project-wide input space leaves stills alone.
    if kind == "video" {
        picture = grade(scene, layer, data, picture)?;
    }
    if let Some(stack) = &stack {
        picture = scene
            .gpu
            .video_effects_image(&picture, stack, at, Part::Effects, layer_mask.as_ref())?;
    }

    // Averaging several samples keeps a large picture from shimmering when it is shrunk. What counts is how far
    // the stored pixels are shrunk, which for a proxy is much less than the original.
    let samples = [0, 1].map(|i| (stored[i] / scale[i]).ceil().clamp(1.0, 4.0));
    let p = [
        region.inset[0],
        region.inset[1],
        region.box_size[0],
        region.box_size[1],
        offset[0],
        offset[1],
        scale[0],
        scale[1],
        f64::from(u8::from(flag("fh"))),
        f64::from(u8::from(flag("fv"))),
        samples[0],
        samples[1],
        size[0],
        size[1],
        stored[0],
        stored[1],
    ]
    .map(|v| v as f32);
    let (w, h) = region.size;
    let mut boxed = scene.gpu.run(include_str!("../fit.wgsl"), w, h, &[&picture], &[&p])?;

    // The picture's own sliders. `filters` stays empty for most clips. Only a blur needs the CPU.
    let mut filters = Vec::new();
    let percent = [
        ("br", style::Filter::Brightness as fn(f64) -> style::Filter),
        ("co", style::Filter::Contrast),
        ("sa", style::Filter::Saturate),
    ];
    for (key, make) in percent {
        let v = number(key, 100.0);
        if v != 100.0 {
            filters.push(make(v / 100.0));
        }
    }
    let hue = number("hu", 0.0);
    if hue != 0.0 {
        filters.push(style::Filter::HueRotate(hue));
    }
    let blur = number("bl", 0.0);
    if blur > 0.0 {
        filters.push(style::Filter::Blur(blur));
    }
    let grey = number("gr", 0.0);
    if grey > 0.0 {
        filters.push(style::Filter::Grayscale(grey / 100.0));
    }
    let sepia = number("se", 0.0);
    if sepia > 0.0 {
        filters.push(style::Filter::Sepia(sepia / 100.0));
    }

    boxed = scene.gpu.filters_within(&boxed, &filters, px)?;

    let mut moved = false;
    for running in time::transitions(data, clip, scene.t) {
        // A dip across two clips replaces the dip of the one on top.
        if running.id == "dip" && scene.dips.contains_key(&layer.id) {
            continue;
        }
        let Some(look) = crate::transition::style(running.id, running.progress, running.side, running.params) else {
            scene.skip(layer, &format!("transition {}", running.id));
            continue;
        };
        let place = crate::layer::Placement {
            size: region.box_size,
            inset: region.inset,
            at: region.inset,
        };
        boxed = scene.gpu.place_image(&boxed, &look, px, place, region.size)?;
        moved = true;
    }

    // The media box hides what overflows it, with its rounded corners.
    let (corners, ellipse) = radii(layer, styles, region.css_size);
    let [tl, tr, br, bl] = corners.map(|r| r * px);
    // Square corners on whole pixels cut nothing that `fit.wgsl` has not already left empty.
    let whole = region.inset.iter().chain(&region.box_size).all(|v| (v - v.round()).abs() < 1e-6);
    if !moved && !ellipse && whole && corners.iter().all(|r| *r <= 0.0) {
        return Ok(Some(boxed));
    }
    let p = [
        region.inset[0],
        region.inset[1],
        region.box_size[0],
        region.box_size[1],
        tl,
        tr,
        br,
        bl,
        f64::from(u8::from(ellipse)),
    ]
    .map(|v| v as f32);
    Ok(Some(scene.gpu.run(include_str!("../clip.wgsl"), w, h, &[&boxed], &[&p])?))
}

/// The shape the editor's overlay elements are clipped to, in output pixels. A media box draws no border.
pub(super) fn outline(scene: &Scene, layer: &Layer, styles: &Styles, css_size: [f64; 2]) -> layer_fx::Shape {
    let (corners, ellipse) = radii(layer, styles, css_size);
    let border = if layer.extra.contains_key("media") {
        0.0
    } else {
        border(styles).ok().flatten().map_or(0.0, |(width, _)| width.floor().max(1.0))
    };
    layer_fx::Shape {
        border: border * scene.px,
        radii: corners.map(|r| r * scene.px),
        ellipse,
    }
}

/// The layer's `box-shadow` list.
fn shadows(styles: &Styles) -> Result<Vec<css::BoxShadow>, String> {
    styles.get("box-shadow").map_or(Ok(Vec::new()), |s| css::box_shadows(s))
}

/// The border's line style, where it is not solid.
fn line_kind(styles: &Styles) -> Option<boxes::Kind> {
    ["border", "border-top-style", "border-style"]
        .iter()
        .filter_map(|k| styles.get(*k))
        .flat_map(|v| css::words(v))
        .find_map(|w| match w {
            "dashed" => Some(boxes::Kind::Dashed),
            "dotted" => Some(boxes::Kind::Dotted),
            "double" => Some(boxes::Kind::Double),
            _ => None,
        })
}

fn border_box(region: Region, corners: [f64; 4], ellipse: bool) -> boxes::Shape {
    let half = region.box_size.map(|v| v / 2.0);
    boxes::Shape {
        centre: [0, 1].map(|i| region.inset[i] + half[i]),
        half,
        radii: corners,
        ellipse,
    }
}
