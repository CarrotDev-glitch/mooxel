@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var<storage, read> p: array<f32>;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4(p * 2.0 - 1.0, 0.0, 1.0);
}

// Chroma and luma key, from the editor. Input and output are straight alpha.
// p: 0 luma mode, 1 tolerance, 2 softness, 3 spill, 4 low, 5 high, 6 luma softness, 7 invert, 8..11 key colour.
fn cbcr(c: vec3<f32>) -> vec2<f32> {
    return vec2(dot(c, vec3(-0.1146, -0.3854, 0.5)), dot(c, vec3(0.5, -0.4542, -0.0458)));
}

@fragment
fn fs(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let s = textureLoad(src, vec2<i32>(at.xy), 0);
    var c = s.rgb;
    let key = vec3(p[8], p[9], p[10]);
    var keep: f32;
    if p[0] < 0.5 {
        let d = distance(cbcr(c), cbcr(key));
        keep = smoothstep(p[1] * 0.5, p[1] * 0.5 + p[2] * 0.5 + 1e-4, d);
    } else {
        let y = dot(c, vec3(0.2126, 0.7152, 0.0722));
        keep = smoothstep(p[4] - p[6] - 1e-4, p[4] + 1e-4, y) * (1.0 - smoothstep(p[5] - 1e-4, p[5] + p[6] + 1e-4, y));
    }
    if p[7] > 0.5 {
        keep = 1.0 - keep;
    }
    // Spill: pull the key colour's dominant channel down to the other two.
    if p[0] < 0.5 && p[3] > 0.0 {
        let m = vec3(
            f32(key.r >= max(key.g, key.b)),
            f32(key.g > key.r && key.g >= key.b),
            f32(key.b > key.r && key.b > key.g),
        );
        let other = (dot(c, vec3(1.0)) - dot(c, m)) * 0.5;
        c -= m * max(0.0, dot(c, m) - other) * p[3];
    }
    return vec4(c, s.a * keep);
}
