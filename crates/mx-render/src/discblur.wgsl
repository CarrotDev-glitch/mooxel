@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var<storage, read> p: array<f32>;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4(p * 2.0 - 1.0, 0.0, 1.0);
}

// Ported from the editor's video effect shaders. The editor samples a premultiplied texture, clamped to the frame.
// p: 0..2 frame size, 2..6 first parameters, 6..10 second, 10 invert, 11..14 key colour.
fn T(uv: vec2<f32>) -> vec4<f32> {
    let size = vec2(p[0], p[1]);
    let q = clamp(uv * size, vec2(0.5), size - 0.5) - 0.5;
    let i = vec2<i32>(floor(q));
    let f = q - floor(q);
    let last = vec2<i32>(size) - 1;
    let top = mix(pre(i), pre(min(i + vec2(1, 0), last)), f.x);
    let low = mix(pre(min(i + vec2(0, 1), last)), pre(min(i + vec2(1, 1), last)), f.x);
    return mix(top, low, f.y);
}

fn pre(q: vec2<i32>) -> vec4<f32> {
    let c = textureLoad(src, q, 0);
    return vec4(c.rgb * c.a, c.a);
}

fn straight(c: vec4<f32>) -> vec4<f32> {
    if c.a <= 0.0 {
        return vec4(0.0);
    }
    return vec4(c.rgb / c.a, c.a);
}

// Offset of sample `i` of the editor's 32-point disc (y up) and its weight.
fn disc(i: u32) -> vec3<f32> {
    let an = f32(i) * 2.39996323;
    let rr = sqrt((f32(i) + 0.5) / 32.0);
    return vec3(cos(an) * rr, -sin(an) * rr, exp(-rr * rr * 2.0));
}

// Disc or directional blur: p[2] radius in pixels, p[3] angle in radians, p[4] > 0.5 for directional.
@fragment
fn fs(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let size = vec2(p[0], p[1]);
    let uv = at.xy / size;
    let r = p[2];
    if r < 0.01 {
        return straight(T(uv));
    }
    var s = vec4(0.0);
    var w = 0.0;
    if p[4] > 0.5 {
        let d = vec2(cos(p[3]), sin(p[3])) * r / size;
        for (var i = -12; i <= 12; i++) {
            let t = f32(i) / 12.0;
            let wt = exp(-t * t * 2.0);
            s += T(uv + d * t) * wt;
            w += wt;
        }
    } else {
        for (var i = 0u; i < 32u; i++) {
            let d = disc(i);
            s += T(uv + d.xy * r / size) * d.z;
            w += d.z;
        }
    }
    return straight(s / w);
}
