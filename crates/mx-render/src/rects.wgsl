struct Layer {
    bounds: vec4<f32>,
    turn: vec4<f32>,
    color: vec4<f32>,
    radii: vec4<f32>,
    color1: vec4<f32>,
    color2: vec4<f32>,
    stops: vec4<f32>,
    shadow: vec4<f32>,
    shade: vec4<f32>,
    edge: vec4<f32>,
    edge_color: vec4<f32>,
    // Stops four to eight and their positions (more_at.x, then more_end.x onwards).
    more: array<vec4<f32>, 5>,
    more_at: vec4<f32>,
    more_end: vec4<f32>,
}

struct Scene {
    count: vec4<f32>,
    layers: array<Layer, 16>,
}

@group(0) @binding(0) var<uniform> scene: Scene;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4(p * 2.0 - 1.0, 0.0, 1.0);
}

fn corner(l: Layer, p: vec2<f32>) -> f32 {
    let top = select(l.radii.x, l.radii.y, p.x > 0.0);
    let bottom = select(l.radii.w, l.radii.z, p.x > 0.0);
    return select(top, bottom, p.y > 0.0);
}

fn coverage(l: Layer, p: vec2<f32>, half: vec2<f32>, r: f32) -> f32 {
    if l.turn.z > 0.5 {
        let k = length(p / half);
        let g = length(p / (half * half));
        return clamp(0.5 - k * (k - 1.0) / max(g, 1e-6), 0.0, 1.0);
    }
    if r <= 0.0 {
        let c = clamp(half - abs(p) + 0.5, vec2(0.0), vec2(1.0));
        return c.x * c.y;
    }
    let q = abs(p) - half + r;
    let d = length(max(q, vec2(0.0))) + min(max(q.x, q.y), 0.0) - r;
    return clamp(0.5 - d, 0.0, 1.0);
}

fn erf2(x: vec2<f32>) -> vec2<f32> {
    let a = abs(x);
    var d = 1.0 + (0.278393 + (0.230389 + 0.078108 * a * a) * a) * a;
    d *= d;
    return sign(x) - sign(x) / (d * d);
}

// Gaussian blur of a rounded box: exact across, sampled down.
fn blurred(p: vec2<f32>, half: vec2<f32>, r: f32, sigma: f32) -> f32 {
    let low = clamp(p.y - half.y, -3.0 * sigma, 3.0 * sigma);
    let high = clamp(p.y + half.y, -3.0 * sigma, 3.0 * sigma);
    let step = (high - low) / 24.0;
    var sum = 0.0;
    for (var i = 0; i < 24; i++) {
        let v = low + step * (f32(i) + 0.5);
        let inside = min(half.y - r - abs(p.y - v), 0.0);
        let w = half.x - r + sqrt(max(r * r - inside * inside, 0.0));
        let e = erf2((p.x + vec2(-w, w)) / (sigma * sqrt(2.0)));
        sum += 0.5 * (e.y - e.x) * exp(-v * v / (2.0 * sigma * sigma)) / (2.5066283 * sigma) * step;
    }
    return sum;
}

fn premultiplied(c: vec4<f32>) -> vec4<f32> {
    return vec4(c.rgb * c.a, c.a);
}

fn fill(l: Layer, p: vec2<f32>) -> vec4<f32> {
    let half = l.bounds.zw - l.edge.y;
    var u = 0.0;
    if l.stops.w > 2.5 {
        u = length(p / half) / sqrt(2.0);
    } else if l.stops.w > 1.5 {
        u = length(p) / length(half);
    } else if l.stops.w > 0.5 {
        let dir = vec2(sin(l.turn.w), -cos(l.turn.w));
        u = dot(p, dir) / (2.0 * dot(half, abs(dir))) + 0.5;
    } else {
        return l.color;
    }
    let first = mix(premultiplied(l.color), premultiplied(l.color1), clamp((u - l.stops.x) / max(l.stops.y - l.stops.x, 1e-5), 0.0, 1.0));
    var mixed = mix(first, premultiplied(l.color2), clamp((u - l.stops.y) / max(l.stops.z - l.stops.y, 1e-5), 0.0, 1.0));
    let at = array<f32, 6>(l.stops.z, l.more_at.x, l.more_at.y, l.more_at.z, l.more_at.w, l.more_end.x);
    let more = array<vec4<f32>, 5>(l.more[0], l.more[1], l.more[2], l.more[3], l.more[4]);
    for (var i = 0; i < 5; i++) {
        mixed = mix(mixed, premultiplied(more[i]), clamp((u - at[i]) / max(at[i + 1] - at[i], 1e-5), 0.0, 1.0));
    }
    return vec4(mixed.rgb / max(mixed.a, 1e-5), mixed.a);
}

fn over(top: vec4<f32>, a: f32, below: vec4<f32>) -> vec4<f32> {
    return vec4(top.rgb * a, a) + below * (1.0 - a);
}

@fragment
fn fs(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    var out = vec4<f32>(0.0);
    for (var i = 0u; i < u32(scene.count.x); i++) {
        let l = scene.layers[i];
        let d = at.xy - l.bounds.xy;
        let c = l.turn.x;
        let s = l.turn.y;
        let p = vec2(c * d.x + s * d.y, c * d.y - s * d.x);
        let half = l.bounds.zw;
        var r = corner(l, p);
        if l.turn.z > 0.5 {
            r = min(half.x, half.y);
        }
        let cover = coverage(l, p, half, r);
        let opacity = l.edge.x;
        if l.shade.a > 0.0 {
            let q = p - l.shadow.xy;
            let a = blurred(q, half, r, max(l.shadow.z, 0.01)) * (1.0 - cover);
            out = over(l.shade, l.shade.a * a * opacity, out);
        }
        var paint = fill(l, p);
        let border = l.edge.y;
        if border > 0.0 {
            let inner = coverage(l, p, half - border, max(r - border, 0.0));
            paint = mix(l.edge_color + paint * (1.0 - l.edge_color.a), paint, inner);
        }
        out = over(paint, paint.a * cover * opacity, out);
    }
    return out;
}
