// A media picture fitted into its box, as `object-fit` and `object-position` place it. Straight alpha in and out.
// p: 0 box x in the output, 1 box y, 2 box width, 3 height, 4 picture x in the box, 5 y, 6 scale x, 7 scale y,
// 8 flip across, 9 flip down, 10 samples across, 11 down, 12 picture width, 13 height, 14 texels per picture
// pixel across, 15 down.
@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var<storage, read> p: array<f32>;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4(p * 2.0 - 1.0, 0.0, 1.0);
}

// Premultiplied; transparent outside.
fn texel(q: vec2<i32>) -> vec4<f32> {
    let size = vec2<i32>(textureDimensions(src));
    if q.x < 0 || q.y < 0 || q.x >= size.x || q.y >= size.y {
        return vec4(0.0);
    }
    let c = textureLoad(src, q, 0);
    return vec4(c.rgb * c.a, c.a);
}

fn sample(at: vec2<f32>) -> vec4<f32> {
    let h = at - 0.5;
    let q = vec2<i32>(floor(h));
    let f = h - floor(h);
    let top = mix(texel(q), texel(q + vec2(1, 0)), f.x);
    let low = mix(texel(q + vec2(0, 1)), texel(q + vec2(1, 1)), f.x);
    return mix(top, low, f.y);
}

@fragment
fn fs(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let inset = vec2(p[0], p[1]);
    let box_size = vec2(p[2], p[3]);
    let offset = vec2(p[4], p[5]);
    let scale = vec2(p[6], p[7]);
    let size = vec2(p[12], p[13]);
    let stored = vec2(p[14], p[15]);
    let samples = vec2(u32(p[10]), u32(p[11]));
    // The pixel's top left corner.
    let corner = floor(at.xy);
    var sum = vec4(0.0);
    for (var sy = 0u; sy < samples.y; sy++) {
        for (var sx = 0u; sx < samples.x; sx++) {
            var local = corner + (vec2(f32(sx), f32(sy)) + 0.5) / vec2<f32>(samples) - inset;
            if local.x < 0.0 || local.y < 0.0 || local.x >= box_size.x || local.y >= box_size.y {
                continue;
            }
            if p[8] > 0.0 {
                local.x = box_size.x - local.x;
            }
            if p[9] > 0.0 {
                local.y = box_size.y - local.y;
            }
            let q = (local - offset) / scale;
            if q.x >= 0.0 && q.y >= 0.0 && q.x <= size.x && q.y <= size.y {
                // The picture's edge pixels carry to its edge.
                sum += sample(clamp(q * stored, vec2(0.5), size * stored - 0.5));
            }
        }
    }
    let c = sum / f32(samples.x * samples.y);
    if c.a <= 0.0 {
        return vec4(0.0);
    }
    return vec4(c.rgb / c.a, c.a);
}
