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

// p: 0..9 output-to-layer homography, 9 opacity, 10 layer width, 11 height, 12 source x of the box,
// 13 clip kind, 14..19 clip values, 19 polygon points, 20 mask kind, 21..26 mask values,
// 26 tile width, 27 tile height, 28 stop count, 29 source y of the box, 30.. stops (position, alpha), then polygon points.
fn inside(at: vec2<f32>) -> bool {
    let kind = u32(p[13]);
    if kind == 1u {
        let lo = vec2(p[14], p[15]);
        let hi = vec2(p[16], p[17]);
        if at.x < lo.x || at.y < lo.y || at.x >= hi.x || at.y >= hi.y {
            return false;
        }
        let r = vec2(p[18], p[19]);
        if r.x <= 0.0 || r.y <= 0.0 {
            return true;
        }
        let d = max(max(lo + r - at, at - (hi - r)), vec2(0.0)) / r;
        return dot(d, d) <= 1.0;
    }
    if kind == 2u {
        let d = (at - vec2(p[14], p[15])) / max(vec2(p[16], p[17]), vec2(1e-6));
        return p[16] > 0.0 && p[17] > 0.0 && dot(d, d) <= 1.0;
    }
    if kind == 3u {
        let n = u32(p[19]);
        let base = 30u + 2u * u32(p[28]);
        var winding = 0;
        for (var i = 0u; i < n; i++) {
            let j = (i + 1u) % n;
            let a = vec2(p[base + 2u * i], p[base + 2u * i + 1u]);
            let b = vec2(p[base + 2u * j], p[base + 2u * j + 1u]);
            let side = (b.x - a.x) * (at.y - a.y) - (at.x - a.x) * (b.y - a.y);
            if a.y <= at.y && b.y > at.y && side > 0.0 {
                winding += 1;
            }
            if a.y > at.y && b.y <= at.y && side < 0.0 {
                winding -= 1;
            }
        }
        return winding != 0;
    }
    return true;
}

fn stop_alpha(t: f32) -> f32 {
    let n = u32(p[28]);
    if t < p[30] {
        return p[31];
    }
    for (var i = 0u; i + 1u < n; i++) {
        let a = 30u + 2u * i;
        if t < p[a + 2u] {
            return mix(p[a + 1u], p[a + 3u], (t - p[a]) / max(p[a + 2u] - p[a], 1e-6));
        }
    }
    return p[30u + 2u * (n - 1u) + 1u];
}

fn mask(at: vec2<f32>) -> f32 {
    let kind = u32(p[20]);
    if kind == 0u {
        return 1.0;
    }
    let tile = vec2(p[26], p[27]);
    if tile.x <= 0.0 || tile.y <= 0.0 {
        return 0.0;
    }
    let q = at - floor(at / tile) * tile;
    if kind == 1u {
        // Direction, then the length of the gradient line.
        return stop_alpha(dot(q - 0.5 * tile, vec2(p[21], p[22])) / max(p[23], 1e-6) + 0.5);
    }
    if kind == 2u {
        return stop_alpha(distance(q, vec2(p[21], p[22])) / max(p[23], 1e-6));
    }
    let d = q - vec2(p[21], p[22]);
    var turn = fract(atan2(d.x, -d.y) / 6.283185307179586 - p[23]);
    if kind == 4u {
        let period = max(p[24], 1e-6);
        turn = turn - floor(turn / period) * period;
    }
    return stop_alpha(turn);
}

@fragment
fn fs(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let h = vec3(
        p[0] * at.x + p[1] * at.y + p[2],
        p[3] * at.x + p[4] * at.y + p[5],
        p[6] * at.x + p[7] * at.y + p[8],
    );
    // Behind the camera.
    if h.z <= 0.0 {
        return vec4(0.0);
    }
    let local = h.xy / h.z;
    var cover = 0.0;
    for (var i = 0u; i < 4u; i++) {
        let offset = vec2(f32(i & 1u), f32(i >> 1u)) * 0.5 - 0.25;
        cover += select(0.0, 0.25, inside(local + offset));
    }
    var m = 0.0;
    if local.x >= 0.0 && local.y >= 0.0 && local.x <= p[10] && local.y <= p[11] || p[12] > 0.0 || p[29] > 0.0 {
        m = mask(local);
    }
    let c = straight(sample(local + vec2(p[12], p[29])));
    return vec4(c.rgb, c.a * cover * m * p[9]);
}
