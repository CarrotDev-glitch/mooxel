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

fn sample(at: vec2<f32>) -> vec4<f32> {
    let p = at - 0.5;
    let q = vec2<i32>(floor(p));
    let f = p - floor(p);
    let top = mix(texel(q), texel(q + vec2(1, 0)), f.x);
    let low = mix(texel(q + vec2(0, 1)), texel(q + vec2(1, 1)), f.x);
    return mix(top, low, f.y);
}

fn straight(c: vec4<f32>) -> vec4<f32> {
    if c.a <= 0.0 {
        return vec4(0.0);
    }
    return vec4(c.rgb / c.a, c.a);
}

// Gaussian along one axis. p: direction x, y, standard deviation, padding added on each side.
@fragment
fn fs(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let dir = vec2(p[0], p[1]);
    let sigma = max(p[2], 1e-3);
    let centre = at.xy - p[3];
    let radius = min(i32(ceil(3.0 * sigma)), 300);
    var sum = vec4(0.0);
    var total = 0.0;
    for (var i = -radius; i <= radius; i++) {
        let w = exp(-0.5 * f32(i * i) / (sigma * sigma));
        sum += sample(centre + dir * f32(i)) * w;
        total += w;
    }
    return straight(sum / total);
}
