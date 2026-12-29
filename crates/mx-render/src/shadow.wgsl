@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var<storage, read> p: array<f32>;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4(p * 2.0 - 1.0, 0.0, 1.0);
}

// The shadow of the picture's alpha, not yet blurred. p: offset x, y, unused x2, colour r, g, b, a.
fn alpha(q: vec2<i32>) -> f32 {
    let size = vec2<i32>(textureDimensions(src));
    if q.x < 0 || q.y < 0 || q.x >= size.x || q.y >= size.y {
        return 0.0;
    }
    return textureLoad(src, q, 0).a;
}

@fragment
fn fs(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let source = at.xy - vec2(p[0], p[1]) - 0.5;
    let q = vec2<i32>(floor(source));
    let f = source - floor(source);
    let top = mix(alpha(q), alpha(q + vec2(1, 0)), f.x);
    let low = mix(alpha(q + vec2(0, 1)), alpha(q + vec2(1, 1)), f.x);
    return vec4(p[4], p[5], p[6], p[7] * mix(top, low, f.y));
}
