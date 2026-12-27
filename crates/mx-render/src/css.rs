//! The parts of CSS values that projects use: colours, lengths, gradients, shadows, filters and transforms.

use crate::style::{Filter, Transform};

pub type Rgba = [f32; 4];

/// Splits at `by` outside brackets, dropping empty parts.
pub fn split(s: &str, by: fn(char) -> bool) -> Vec<&str> {
    let (mut out, mut depth, mut start) = (Vec::new(), 0u32, 0);
    for (i, c) in s.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ if depth == 0 && by(c) => {
                out.push(&s[start..i]);
                start = i + c.len_utf8();
            }
            _ => {}
        }
    }
    out.push(&s[start..]);
    out.into_iter().map(str::trim).filter(|p| !p.is_empty()).collect()
}

pub fn words(s: &str) -> Vec<&str> {
    split(s, |c| c.is_whitespace())
}

pub fn list(s: &str) -> Vec<&str> {
    split(s, |c| c == ',')
}

/// `name(arguments)`.
pub fn function(s: &str) -> Option<(&str, &str)> {
    let (name, rest) = s.trim().split_once('(')?;
    Some((name, rest.strip_suffix(')')?))
}

/// The basic CSS colour keywords, beyond white, black and transparent.
const NAMED: [(&str, [u8; 3]); 16] = [
    ("red", [255, 0, 0]),
    ("lime", [0, 255, 0]),
    ("green", [0, 128, 0]),
    ("blue", [0, 0, 255]),
    ("yellow", [255, 255, 0]),
    ("aqua", [0, 255, 255]),
    ("fuchsia", [255, 0, 255]),
    ("gray", [128, 128, 128]),
    ("grey", [128, 128, 128]),
    ("silver", [192, 192, 192]),
    ("maroon", [128, 0, 0]),
    ("navy", [0, 0, 128]),
    ("olive", [128, 128, 0]),
    ("purple", [128, 0, 128]),
    ("teal", [0, 128, 128]),
    ("orange", [255, 165, 0]),
];

/// Straight RGBA in 0..=1.
pub fn colour(s: &str) -> Result<Rgba, String> {
    let s = s.trim();
    let bad = || format!("unsupported colour: {s}");
    if let Some(digits) = s.strip_prefix('#') {
        if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(bad());
        }
        let n: Vec<u8> = digits.bytes().filter_map(|b| (b as char).to_digit(16)).map(|d| d as u8).collect();
        let v: Vec<u8> = match n.len() {
            3 | 4 => n.iter().map(|d| d * 17).collect(),
            6 | 8 => n.chunks(2).map(|p| p[0] * 16 + p[1]).collect(),
            _ => return Err(bad()),
        };
        let c = |i: usize| v.get(i).map_or(1.0, |v| f32::from(*v) / 255.0);
        return Ok([c(0), c(1), c(2), c(3)]);
    }
    match s {
        "transparent" => return Ok([0.0; 4]),
        "white" => return Ok([1.0; 4]),
        "black" => return Ok([0.0, 0.0, 0.0, 1.0]),
        _ => {}
    }
    if let Some((_, [r, g, b])) = NAMED.iter().find(|(name, _)| s.eq_ignore_ascii_case(name)) {
        let channel = |v: &u8| f32::from(*v) / 255.0;
        return Ok([channel(r), channel(g), channel(b), 1.0]);
    }
    let (name, args) = function(s).ok_or_else(bad)?;
    if name == "hsl" || name == "hsla" {
        return hsl(args).ok_or_else(bad);
    }
    if name != "rgb" && name != "rgba" {
        return Err(bad());
    }
    let v: Vec<f32> = args
        .split(|c: char| c == ',' || c == '/' || c.is_whitespace())
        .filter(|p| !p.is_empty())
        .map(|p| p.parse::<f32>().map_err(|_| bad()))
        .collect::<Result<_, _>>()?;
    match v[..] {
        [r, g, b] => Ok([r / 255.0, g / 255.0, b / 255.0, 1.0]),
        [r, g, b, a] => Ok([r / 255.0, g / 255.0, b / 255.0, a.clamp(0.0, 1.0)]),
        _ => Err(bad()),
    }
}

/// The arguments of `hsl()`: hue in degrees, saturation and lightness in percent, and an optional alpha.
fn hsl(args: &str) -> Option<Rgba> {
    let v: Vec<&str> = args
        .split(|c: char| c == ',' || c == '/' || c.is_whitespace())
        .filter(|p| !p.is_empty())
        .collect();
    if !(3..=4).contains(&v.len()) {
        return None;
    }
    let number = |s: &str| s.parse::<f32>().ok().filter(|v| v.is_finite());
    let percent = |s: &str| s.strip_suffix('%').and_then(number).map(|v| (v / 100.0).clamp(0.0, 1.0));
    let hue = number(v[0].trim_end_matches("deg"))?.rem_euclid(360.0);
    let (s, l) = (percent(v[1])?, percent(v[2])?);
    let alpha = match v.get(3) {
        Some(a) => percent(a).or_else(|| number(a))?.clamp(0.0, 1.0),
        None => 1.0,
    };
    let channel = |n: f32| {
        let k = (n + hue / 30.0) % 12.0;
        l - s * l.min(1.0 - l) * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
    };
    Some([channel(0.0), channel(8.0), channel(4.0), alpha])
}

/// A number with an optional `px`.
pub fn px(s: &str) -> Option<f64> {
    s.trim().trim_end_matches("px").parse().ok().filter(|v: &f64| v.is_finite())
}

/// A length in pixels, or a percentage of `of`.
pub fn length(s: &str, of: f64) -> Option<f64> {
    match s.trim().strip_suffix('%') {
        Some(p) => p.parse::<f64>().ok().map(|v| v / 100.0 * of),
        None => px(s),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Gradient {
    pub radial: bool,
    /// A radial gradient shaped like the box. CSS does this unless `circle` is written.
    pub ellipse: bool,
    /// CSS angle in degrees.
    pub angle: f64,
    /// `to <corner>`: the corner's horizontal and vertical direction. The angle then depends on the box.
    pub corner: Option<[f64; 2]>,
    /// Position in 0..=1 and colour.
    pub stops: Vec<(f64, Rgba)>,
}

/// `linear-gradient(..)` or `radial-gradient(circle, ..)`.
pub fn gradient(s: &str) -> Result<Gradient, String> {
    let bad = || format!("unsupported gradient: {s}");
    let (name, args) = function(s).ok_or_else(bad)?;
    let mut parts = list(args);
    let radial = match name {
        "linear-gradient" => false,
        "radial-gradient" => true,
        _ => return Err(bad()),
    };
    let mut angle = 180.0;
    let mut corner = None;
    let ellipse = radial && !parts.first().is_some_and(|p| p.starts_with("circle"));
    if let Some(first) = parts.first() {
        if radial && (first.starts_with("circle") || first.starts_with("ellipse")) {
            parts.remove(0);
        } else if !radial {
            let named = match *first {
                "to top" => Some(0.0),
                "to right" => Some(90.0),
                "to bottom" => Some(180.0),
                "to left" => Some(270.0),
                v => v.strip_suffix("deg").and_then(|v| v.parse().ok()),
            };
            corner = match *first {
                "to top right" | "to right top" => Some([1.0, -1.0]),
                "to bottom right" | "to right bottom" => Some([1.0, 1.0]),
                "to bottom left" | "to left bottom" => Some([-1.0, 1.0]),
                "to top left" | "to left top" => Some([-1.0, -1.0]),
                _ => None,
            };
            if let Some(a) = named {
                angle = a;
            }
            if named.is_some() || corner.is_some() {
                parts.remove(0);
            }
        }
    }
    let mut stops = Vec::new();
    for part in &parts {
        let w = words(part);
        let colour = colour(w.first().ok_or_else(bad)?)?;
        if w.len() > 3 {
            return Err(bad());
        }
        // Only percentages (and a bare 0) can be placed without knowing the box; anything else is reported.
        let position = |p: &&str| match p.strip_suffix('%') {
            Some(v) => v.parse::<f64>().map(|v| Some(v / 100.0)).map_err(|_| bad()),
            None if *p == "0" || *p == "0px" => Ok(Some(0.0)),
            None => Err(bad()),
        };
        if w.len() == 1 {
            stops.push((None, colour));
        }
        // `red 10% 20%` is two stops of one colour.
        for p in &w[1..] {
            stops.push((position(p)?, colour));
        }
    }
    if stops.len() < 2 {
        return Err(bad());
    }
    // Missing positions are spread evenly between their neighbours.
    let last = stops.len() - 1;
    stops[0].0.get_or_insert(0.0);
    stops[last].0.get_or_insert(1.0);
    let mut out: Vec<(f64, Rgba)> = Vec::with_capacity(stops.len());
    let mut i = 0;
    while i < stops.len() {
        if let Some(at) = stops[i].0 {
            let at = out.last().map_or(at, |p| at.max(p.0));
            out.push((at, stops[i].1));
            i += 1;
            continue;
        }
        let next = (i..stops.len()).find(|j| stops[*j].0.is_some()).unwrap_or(last);
        let from = out.last().map_or(0.0, |p| p.0);
        let to = stops[next].0.unwrap_or(1.0).max(from);
        let count = (next - i + 1) as f64;
        for (k, stop) in stops[i..next].iter().enumerate() {
            out.push((from + (to - from) * (k + 1) as f64 / count, stop.1));
        }
        i = next;
    }
    Ok(Gradient {
        radial,
        ellipse,
        angle,
        corner,
        stops: out,
    })
}

impl Gradient {
    /// The CSS angle in degrees for a `w` x `h` box. For a corner, the other two corners share a colour.
    pub fn angle_in(&self, w: f64, h: f64) -> f64 {
        match self.corner {
            Some([x, y]) => (x * h).atan2(-y * w).to_degrees(),
            None => self.angle,
        }
    }

    /// Colour at a pixel of a `w` x `h` box.
    pub fn at(&self, x: f64, y: f64, w: f64, h: f64) -> Rgba {
        let t = if self.ellipse {
            ((x - w / 2.0) / w.max(1e-9)).hypot((y - h / 2.0) / h.max(1e-9)) * std::f64::consts::SQRT_2
        } else if self.radial {
            (x - w / 2.0).hypot(y - h / 2.0) / (w / 2.0).hypot(h / 2.0).max(1e-9)
        } else {
            let (s, c) = self.angle_in(w, h).to_radians().sin_cos();
            let length = (w * s).abs() + (h * c).abs();
            0.5 + ((x - w / 2.0) * s - (y - h / 2.0) * c) / length.max(1e-9)
        };
        let mut before = self.stops[0];
        for stop in &self.stops {
            if t < stop.0 {
                let u = ((t - before.0) / (stop.0 - before.0).max(1e-9)).clamp(0.0, 1.0) as f32;
                return mix(before.1, stop.1, u);
            }
            before = *stop;
        }
        before.1
    }
}

/// Blends two straight colours as CSS gradients do, premultiplied, so that a clear stop adds no colour.
fn mix(a: Rgba, b: Rgba, u: f32) -> Rgba {
    let alpha = a[3] + (b[3] - a[3]) * u;
    let channel = |i: usize| (a[i] * a[3] + (b[i] * b[3] - a[i] * a[3]) * u) / alpha.max(1e-6);
    [channel(0), channel(1), channel(2), alpha]
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shadow {
    /// CSS pixels.
    pub offset: [f64; 2],
    pub blur: f64,
    pub colour: Rgba,
}

/// The first outer shadow of a `box-shadow` or a `drop-shadow()` argument. Colour may come first or last.
pub fn shadow(s: &str) -> Result<Option<Shadow>, String> {
    let Some(first) = list(s).into_iter().find(|v| !v.contains("inset") && *v != "none") else {
        return Ok(None);
    };
    let mut lengths = Vec::new();
    let mut paint = [0.0, 0.0, 0.0, 1.0];
    for word in words(first) {
        match px(word) {
            Some(v) => lengths.push(v),
            None => paint = colour(word)?,
        }
    }
    if lengths.len() < 2 {
        return Err(format!("unsupported shadow: {s}"));
    }
    Ok(Some(Shadow {
        offset: [lengths[0], lengths[1]],
        blur: lengths.get(2).copied().unwrap_or(0.0).max(0.0),
        colour: paint,
    }))
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoxShadow {
    pub shadow: Shadow,
    /// CSS pixels.
    pub spread: f64,
    pub inset: bool,
}

/// Every shadow of a `box-shadow` list, the topmost first.
pub fn box_shadows(s: &str) -> Result<Vec<BoxShadow>, String> {
    list(s)
        .into_iter()
        .filter(|item| *item != "none")
        .take(16)
        .map(|item| {
            let inset = words(item).contains(&"inset");
            let rest: Vec<&str> = words(item).into_iter().filter(|w| *w != "inset").collect();
            let lengths: Vec<f64> = rest.iter().filter_map(|w| px(w)).collect();
            let shadow = shadow(&rest.join(" "))?.ok_or_else(|| format!("unsupported shadow: {item}"))?;
            Ok(BoxShadow {
                shadow,
                spread: lengths.get(3).copied().unwrap_or(0.0),
                inset,
            })
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ElementFilter {
    Plain(Filter),
    Shadow(Shadow),
}

/// A `filter` value. Unknown functions are an error so that they can be reported.
pub fn filters(s: &str) -> Result<Vec<ElementFilter>, String> {
    let s = s.trim();
    if s.is_empty() || s == "none" {
        return Ok(Vec::new());
    }
    words(s)
        .into_iter()
        .map(|word| {
            let bad = || format!("unsupported filter: {word}");
            let (name, args) = function(word).ok_or_else(bad)?;
            if name == "drop-shadow" {
                return shadow(args)?.map(ElementFilter::Shadow).ok_or_else(bad);
            }
            let args = args.trim();
            let number = match name {
                "blur" => px(args),
                "hue-rotate" => args.trim_end_matches("deg").parse().ok(),
                _ => match args.strip_suffix('%') {
                    Some(p) => p.parse::<f64>().ok().map(|v| v / 100.0),
                    None => args.parse().ok(),
                },
            }
            .ok_or_else(bad)?;
            let filter = match name {
                "blur" => Filter::Blur(number),
                "brightness" => Filter::Brightness(number),
                "contrast" => Filter::Contrast(number),
                "saturate" => Filter::Saturate(number),
                "grayscale" => Filter::Grayscale(number.min(1.0)),
                "sepia" => Filter::Sepia(number.min(1.0)),
                "invert" => Filter::Invert(number.min(1.0)),
                "hue-rotate" => Filter::HueRotate(number),
                _ => return Err(bad()),
            };
            Ok(ElementFilter::Plain(filter))
        })
        .collect()
}

/// `transform-origin` as percentages of the box. A third (z) value has no effect on a flat layer.
pub fn transform_origin(s: &str, size: [f64; 2]) -> Result<Option<[f64; 2]>, String> {
    let mut parts = words(s.trim());
    if parts.is_empty() {
        return Ok(None);
    }
    // Keywords may come in either order.
    if matches!(parts[0], "top" | "bottom") || matches!(parts.get(1), Some(&("left" | "right"))) {
        if parts.len() == 1 {
            parts.insert(0, "center");
        } else {
            parts.swap(0, 1);
        }
    }
    let percent = |i: usize| match parts.get(i).copied() {
        None | Some("center") => Some(50.0),
        Some("left" | "top") => Some(0.0),
        Some("right" | "bottom") => Some(100.0),
        Some(v) => length(v, size[i]).map(|v| v / size[i].max(1e-9) * 100.0),
    };
    match (percent(0), percent(1)) {
        (Some(x), Some(y)) => Ok(Some([x, y])),
        _ => Err(format!("unsupported transform-origin: {s}")),
    }
}

/// A 2D `transform` value for a box of `size` CSS pixels. Translations become percentages of the box.
pub fn transforms(s: &str, size: [f64; 2]) -> Result<Vec<Transform>, String> {
    let s = s.trim();
    if s.is_empty() || s == "none" {
        return Ok(Vec::new());
    }
    words(s)
        .into_iter()
        .map(|word| {
            let bad = || format!("unsupported transform: {word}");
            let (name, args) = function(word).ok_or_else(bad)?;
            let args = list(args);
            let first = *args.first().ok_or_else(bad)?;
            let angle = || first.trim_end_matches("deg").parse::<f64>().map_err(|_| bad());
            let number = |i: usize| args.get(i).and_then(|v| v.parse::<f64>().ok());
            let percent = |i: usize, of: f64| args.get(i).and_then(|v| length(v, of)).map(|v| v / of.max(1e-9) * 100.0);
            Ok(match name {
                "rotate" | "rotateZ" => Transform::Rotate(angle()?),
                "skewX" => Transform::SkewX(angle()?),
                "skewY" => Transform::SkewY(angle()?),
                "scale" => Transform::Scale2(number(0).ok_or_else(bad)?, number(1).or(number(0)).ok_or_else(bad)?),
                "scaleX" => Transform::ScaleX(number(0).ok_or_else(bad)?),
                "scaleY" => Transform::ScaleY(number(0).ok_or_else(bad)?),
                "translate" => Transform::Translate(percent(0, size[0]).ok_or_else(bad)?, percent(1, size[1]).unwrap_or(0.0)),
                "translateX" => Transform::TranslateX(percent(0, size[0]).ok_or_else(bad)?),
                "translateY" => Transform::TranslateY(percent(0, size[1]).ok_or_else(bad)?),
                _ => return Err(bad()),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_hsl_corners_and_double_positions() {
        assert_eq!(colour("hsl(0, 100%, 50%)").unwrap(), [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(colour("hsla(120deg, 100%, 50%, 0.5)").unwrap(), [0.0, 1.0, 0.0, 0.5]);
        assert!(colour("hsl(0, 1, 1)").is_err());
        let g = gradient("linear-gradient(to top right, #000000, #ffffff)").unwrap();
        // The top left and bottom right corners are both half way, whatever the box's shape.
        assert!((g.at(0.0, 0.0, 200.0, 40.0)[0] - 0.5).abs() < 1e-6);
        assert!((g.at(200.0, 40.0, 200.0, 40.0)[0] - 0.5).abs() < 1e-6);
        assert!(g.at(200.0, 0.0, 200.0, 40.0)[0] > 0.999);
        let hard = gradient("linear-gradient(red 0 50%, blue 50% 100%)").unwrap();
        assert_eq!(hard.stops.iter().map(|s| s.0).collect::<Vec<_>>(), [0.0, 0.5, 0.5, 1.0]);
        assert!(gradient("linear-gradient(red 10px, blue)").is_err());
    }

    #[test]
    fn reads_the_forms_the_editor_writes() {
        assert_eq!(colour("#fff").unwrap(), [1.0; 4]);
        assert_eq!(colour("rgba(255, 0, 0, 0.5)").unwrap(), [1.0, 0.0, 0.0, 0.5]);
        assert!(colour("url(x)").is_err());
        assert_eq!(colour("Red").unwrap(), [1.0, 0.0, 0.0, 1.0]);
        // Half way to clear keeps the colour, and the default radial shape follows the box.
        let fade = gradient("radial-gradient(#ff0000, transparent)").unwrap();
        assert!(fade.ellipse);
        let edge = fade.at(150.0, 20.0, 200.0, 40.0);
        assert_eq!(edge[0], 1.0);
        assert!(edge[3] > 0.0 && edge[3] < 1.0);
        let g = gradient("linear-gradient(135deg, rgb(0, 0, 0), #ffffff 50%, #000000)").unwrap();
        assert_eq!(g.stops.iter().map(|s| s.0).collect::<Vec<_>>(), [0.0, 0.5, 1.0]);
        let a = shadow("0px 14px 30px rgba(0,0,0,0.6)").unwrap().unwrap();
        let b = shadow("rgba(0, 0, 0, 0.6) 0px 14px 30px 0px").unwrap().unwrap();
        assert_eq!(a, b);
        assert_eq!(filters("blur(1.2px) brightness(120%)").unwrap().len(), 2);
    }
}
