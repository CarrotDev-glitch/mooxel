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

// A storage buffer, read one field at a time. Copying a whole layer (or the uniform array this once was) into
// every pixel is suspected of costing about a second a frame on NVIDIA.
struct Scene {
    count: vec4<f32>,
    layers: array<Layer>,
}

@group(0) @binding(0) var<storage, read> scene: Scene;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4(p * 2.0 - 1.0, 0.0, 1.0);
}

fn corner(i: u32, p: vec2<f32>) -> f32 {
    let radii = scene.layers[i].radii;
    let top = select(radii.x, radii.y, p.x > 0.0);
    let bottom = select(radii.w, radii.z, p.x > 0.0);
    return select(top, bottom, p.y > 0.0);
}

fn coverage(ellipse: bool, p: vec2<f32>, half: vec2<f32>, r: f32) -> f32 {
    if ellipse {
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

fn fill(i: u32, p: vec2<f32>) -> vec4<f32> {
    let kind = scene.layers[i].stops.w;
    if kind <= 0.5 {
        return scene.layers[i].color;
    }
    let half = scene.layers[i].bounds.zw - scene.layers[i].edge.y;
    var u = 0.0;
    if kind > 2.5 {
        u = length(p / half) / sqrt(2.0);
    } else if kind > 1.5 {
        u = length(p) / length(half);
    } else {
        let angle = scene.layers[i].turn.w;
        let dir = vec2(sin(angle), -cos(angle));
        u = dot(p, dir) / (2.0 * dot(half, abs(dir))) + 0.5;
    }
    let stops = scene.layers[i].stops.xyz;
    let first = mix(premultiplied(scene.layers[i].color), premultiplied(scene.layers[i].color1), clamp((u - stops.x) / max(stops.y - stops.x, 1e-5), 0.0, 1.0));
    var mixed = mix(first, premultiplied(scene.layers[i].color2), clamp((u - stops.y) / max(stops.z - stops.y, 1e-5), 0.0, 1.0));
    let more_at = scene.layers[i].more_at;
    var at = array<f32, 6>(stops.z, more_at.x, more_at.y, more_at.z, more_at.w, scene.layers[i].more_end.x);
    for (var k = 0; k < 5; k++) {
        mixed = mix(mixed, premultiplied(scene.layers[i].more[k]), clamp((u - at[k]) / max(at[k + 1] - at[k], 1e-5), 0.0, 1.0));
    }
    return vec4(mixed.rgb / max(mixed.a, 1e-5), mixed.a);
}

fn over(top: vec4<f32>, a: f32, below: vec4<f32>) -> vec4<f32> {
    return vec4(top.rgb * a, a) + below * (1.0 - a);
}

@fragment
fn fs(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    var out = vec4<f32>(0.0);
    let count = u32(scene.count.x);
    for (var i = 0u; i < count; i++) {
        let bounds = scene.layers[i].bounds;
        let turn = scene.layers[i].turn;
        let d = at.xy - bounds.xy;
        let c = turn.x;
        let s = turn.y;
        let p = vec2(c * d.x + s * d.y, c * d.y - s * d.x);
        let half = bounds.zw;
        let ellipse = turn.z > 0.5;
        var r = corner(i, p);
        if ellipse {
            r = min(half.x, half.y);
        }
        let cover = coverage(ellipse, p, half, r);
        let opacity = scene.layers[i].edge.x;
        let shade = scene.layers[i].shade;
        // Under a fully covered pixel the shadow cannot be seen, and it is the costly part.
        if shade.a > 0.0 && cover < 1.0 {
            let shadow = scene.layers[i].shadow;
            let a = blurred(p - shadow.xy, half, r, max(shadow.z, 0.01)) * (1.0 - cover);
            out = over(shade, shade.a * a * opacity, out);
        }
        if cover <= 0.0 {
            continue;
        }
        var paint = fill(i, p);
        let border = scene.layers[i].edge.y;
        if border > 0.0 {
            let inner = coverage(ellipse, p, half - border, max(r - border, 0.0));
            let edge = scene.layers[i].edge_color;
            paint = mix(edge + paint * (1.0 - edge.a), paint, inner);
        }
        out = over(paint, paint.a * cover * opacity, out);
    }
    return out;
}
