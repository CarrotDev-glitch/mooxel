//! What a transition does to a layer, with the meaning of the CSS properties the editor sets.
//! Lengths in `%` are of the layer, lengths in `px` are CSS pixels.

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Transform {
    Perspective(f64),
    Translate(f64, f64),
    TranslateX(f64),
    TranslateY(f64),
    TranslateZ(f64),
    Rotate(f64),
    RotateX(f64),
    RotateY(f64),
    RotateZ(f64),
    SkewX(f64),
    SkewY(f64),
    Scale(f64),
    Scale2(f64, f64),
    ScaleX(f64),
    ScaleY(f64),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Filter {
    Blur(f64),
    Brightness(f64),
    Contrast(f64),
    Saturate(f64),
    Grayscale(f64),
    Sepia(f64),
    Invert(f64),
    HueRotate(f64),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Clip {
    /// Top, right, bottom, left, and the corner radius, all in percent.
    Inset {
        sides: [f64; 4],
        round: f64,
    },
    /// Radius in percent, centred.
    Circle(f64),
    Ellipse(f64, f64),
    Polygon(Vec<[f64; 2]>),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shape {
    /// CSS gradient angle: 0 points up, 90 to the right.
    Linear(f64),
    /// Circle at a point, reaching the farthest corner.
    Radial([f64; 2]),
    Conic {
        from: f64,
        at: [f64; 2],
        repeat: bool,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Mask {
    pub shape: Shape,
    /// Position (percent, or degrees for conic) and alpha.
    pub stops: Vec<(f64, f64)>,
    /// Size of the repeating tile in percent.
    pub tile: Option<[f64; 2]>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Style {
    pub opacity: Option<f64>,
    pub transform: Vec<Transform>,
    pub filter: Vec<Filter>,
    pub clip: Option<Clip>,
    /// Transform origin in percent. The centre if not set.
    pub origin: Option<[f64; 2]>,
    pub mask: Option<Mask>,
}

impl Style {
    /// Canonical CSS text without units, keyed like the editor's descriptor (`o t f c to m ms`).
    /// Mask colours are written `K` (opaque) and `T` (transparent).
    pub fn css(&self) -> Vec<(&'static str, String)> {
        use Filter as F;
        use Transform as T;
        let mut out = Vec::new();
        if let Some(o) = self.opacity {
            out.push(("o", o.to_string()));
        }
        let t: Vec<String> = self
            .transform
            .iter()
            .map(|t| match *t {
                T::Perspective(v) => format!("perspective({v})"),
                T::Translate(a, b) => format!("translate({a},{b})"),
                T::TranslateX(v) => format!("translateX({v})"),
                T::TranslateY(v) => format!("translateY({v})"),
                T::TranslateZ(v) => format!("translateZ({v})"),
                T::Rotate(v) => format!("rotate({v})"),
                T::RotateX(v) => format!("rotateX({v})"),
                T::RotateY(v) => format!("rotateY({v})"),
                T::RotateZ(v) => format!("rotateZ({v})"),
                T::SkewX(v) => format!("skewX({v})"),
                T::SkewY(v) => format!("skewY({v})"),
                T::Scale(v) => format!("scale({v})"),
                T::Scale2(a, b) => format!("scale({a},{b})"),
                T::ScaleX(v) => format!("scaleX({v})"),
                T::ScaleY(v) => format!("scaleY({v})"),
            })
            .collect();
        if !t.is_empty() {
            out.push(("t", t.join(" ")));
        }
        let f: Vec<String> = self
            .filter
            .iter()
            .map(|f| match *f {
                F::Blur(v) => format!("blur({v})"),
                F::Brightness(v) => format!("brightness({v})"),
                F::Contrast(v) => format!("contrast({v})"),
                F::Saturate(v) => format!("saturate({v})"),
                F::Grayscale(v) => format!("grayscale({v})"),
                F::Sepia(v) => format!("sepia({v})"),
                F::Invert(v) => format!("invert({v})"),
                F::HueRotate(v) => format!("hue-rotate({v})"),
            })
            .collect();
        if !f.is_empty() {
            out.push(("f", f.join(" ")));
        }
        if let Some(c) = &self.clip {
            let text = match c {
                Clip::Inset {
                    sides: [t, r, b, l],
                    round,
                } if *round == 0.0 => format!("inset({t} {r} {b} {l})"),
                Clip::Inset {
                    sides: [t, r, b, l],
                    round,
                } => format!("inset({t} {r} {b} {l} round {round})"),
                Clip::Circle(r) => format!("circle({r} at 50 50)"),
                Clip::Ellipse(x, y) => format!("ellipse({x} {y} at 50 50)"),
                Clip::Polygon(p) => {
                    let p: Vec<String> = p.iter().map(|v| format!("{} {}", v[0], v[1])).collect();
                    format!("polygon({})", p.join(","))
                }
            };
            out.push(("c", text));
        }
        if let Some([x, y]) = self.origin {
            out.push(("to", format!("{x} {y}")));
        }
        if let Some(m) = &self.mask {
            let head = match m.shape {
                Shape::Linear(a) => format!("linear-gradient({a}"),
                Shape::Radial([x, y]) => format!("radial-gradient(circle at {x} {y}"),
                Shape::Conic { from, at: [x, y], repeat } => {
                    let prefix = if repeat { "repeating-" } else { "" };
                    format!("{prefix}conic-gradient(from {from} at {x} {y}")
                }
            };
            let stops: Vec<String> = m
                .stops
                .iter()
                .map(|(at, a)| format!("{} {at}", if *a > 0.5 { "K" } else { "T" }))
                .collect();
            out.push(("m", format!("{head},{})", stops.join(","))));
            if let Some([w, h]) = m.tile {
                out.push(("ms", format!("{w} {h}")));
            }
        }
        out
    }
}
