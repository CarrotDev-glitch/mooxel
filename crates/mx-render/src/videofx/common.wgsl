// The editor's video effect shaders, one module per pass: FXC (Direct3D 12) cannot compile them as one.
// Input and output hold straight alpha; effects work premultiplied, as the editor's textures are.
// `uv` runs from the top left. Each pass is this file, its own file and, for an effect, `effect.wgsl`.
// p: 0 kind, 1 seed, 2..6 uA, 6..10 uB, 10 region type, 11 invert, 12 feather, 13 strength, 14..18 region box,
// 18..21 luma range, 21..30 homography rows, 30..33 key colour.
@group(0) @binding(0) var src: texture_2d<f32>;

const W = vec3<f32>(0.2126, 0.7152, 0.0722);
const GOLDEN: f32 = 2.39996323;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4(p * 2.0 - 1.0, 0.0, 1.0);
}

fn size() -> vec2<f32> {
    return vec2<f32>(textureDimensions(src));
}

fn raw(q: vec2<i32>) -> vec4<f32> {
    let n = vec2<i32>(textureDimensions(src));
    return textureLoad(src, clamp(q, vec2<i32>(0), n - 1), 0);
}

fn pre(q: vec2<i32>) -> vec4<f32> {
    let c = raw(q);
    return vec4(c.rgb * c.a, c.a);
}

// Bilinear, clamped to the edge. Straight alpha if `straight`, otherwise premultiplied.
fn bilinear(uv: vec2<f32>, straight: bool) -> vec4<f32> {
    let h = 0.5 / size();
    let at = clamp(uv, h, 1.0 - h) * size() - 0.5;
    let q = vec2<i32>(floor(at));
    let f = at - floor(at);
    var a = pre(q);
    var b = pre(q + vec2(1, 0));
    var c = pre(q + vec2(0, 1));
    var d = pre(q + vec2(1, 1));
    if straight {
        a = raw(q);
        b = raw(q + vec2(1, 0));
        c = raw(q + vec2(0, 1));
        d = raw(q + vec2(1, 1));
    }
    return mix(mix(a, b, f.x), mix(c, d, f.x), f.y);
}

fn t(uv: vec2<f32>) -> vec4<f32> {
    return bilinear(uv, false);
}

fn hash(q: vec2<f32>) -> f32 {
    return fract(sin(dot(q, vec2(12.9898, 78.233))) * 43758.5453);
}

fn disc(i: i32, n: f32) -> vec3<f32> {
    let an = f32(i) * GOLDEN;
    let rr = sqrt((f32(i) + 0.5) / n);
    return vec3(cos(an) * rr, sin(an) * rr, rr);
}

fn cbcr(c: vec3<f32>) -> vec2<f32> {
    return vec2(dot(c, vec3(-0.1146, -0.3854, 0.5)), dot(c, vec3(0.5, -0.4542, -0.0458)));
}

fn unpremultiply(c: vec4<f32>) -> vec4<f32> {
    if c.a <= 0.0 {
        return vec4(0.0);
    }
    return vec4(min(c.rgb / c.a, vec3(1.0)), c.a);
}
