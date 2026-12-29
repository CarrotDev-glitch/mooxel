@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var<storage, read> p: array<f32>;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4(p * 2.0 - 1.0, 0.0, 1.0);
}

fn texel(q: vec2<i32>) -> vec4<f32> {
    let size = vec2<i32>(textureDimensions(src));
    if q.x < 0 || q.y < 0 || q.x >= size.x || q.y >= size.y {
        return vec4(0.0);
    }
    let c = textureLoad(src, q, 0);
    return vec4(c.rgb * c.a, c.a);
}

fn straight(c: vec4<f32>) -> vec4<f32> {
    if c.a <= 0.0 {
        return vec4(0.0);
    }
    return vec4(c.rgb / c.a, c.a);
}

// Back to full size, p[0] times larger, interpolating between the pixels of `src`.
@fragment
fn fs(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let from_small = at.xy / p[0] - 0.5;
    let q = vec2<i32>(floor(from_small));
    let f = from_small - floor(from_small);
    let top = mix(texel(q), texel(q + vec2(1, 0)), f.x);
    let low = mix(texel(q + vec2(0, 1)), texel(q + vec2(1, 1)), f.x);
    return straight(mix(top, low, f.y));
}
