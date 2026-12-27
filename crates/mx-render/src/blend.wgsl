@group(0) @binding(0) var back: texture_2d<f32>;
@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var<uniform> mode: vec4<u32>;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4(p * 2.0 - 1.0, 0.0, 1.0);
}

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3(0.299, 0.587, 0.114));
}

fn burn(b: vec3<f32>, s: vec3<f32>) -> vec3<f32> {
    let r = 1.0 - min(vec3(1.0), (1.0 - b) / max(s, vec3(1e-6)));
    return select(r, vec3(0.0), s <= vec3(0.0));
}

fn dodge(b: vec3<f32>, s: vec3<f32>) -> vec3<f32> {
    let r = min(vec3(1.0), b / max(1.0 - s, vec3(1e-6)));
    return select(r, vec3(1.0), s >= vec3(1.0));
}

fn soft_light(b: vec3<f32>, s: vec3<f32>) -> vec3<f32> {
    let d = select(sqrt(b), ((16.0 * b - 12.0) * b + 4.0) * b, b <= vec3(0.25));
    let dark = b - (1.0 - 2.0 * s) * b * (1.0 - b);
    return select(b + (2.0 * s - 1.0) * (d - b), dark, s <= vec3(0.5));
}

// Non-separable modes, from the W3C Compositing and Blending spec. Its luma weights differ from `luma`.
fn lum(c: vec3<f32>) -> f32 {
    return dot(c, vec3(0.3, 0.59, 0.11));
}

fn set_lum(c: vec3<f32>, l: f32) -> vec3<f32> {
    var r = c + (l - lum(c));
    let m = lum(r);
    let low = min(r.x, min(r.y, r.z));
    let high = max(r.x, max(r.y, r.z));
    if low < 0.0 {
        r = m + (r - m) * m / (m - low);
    }
    if high > 1.0 {
        r = m + (r - m) * (1.0 - m) / (high - m);
    }
    return r;
}

fn sat(c: vec3<f32>) -> f32 {
    return max(c.x, max(c.y, c.z)) - min(c.x, min(c.y, c.z));
}

fn set_sat(c: vec3<f32>, s: f32) -> vec3<f32> {
    let range = sat(c);
    if range <= 0.0 {
        return vec3(0.0);
    }
    return (c - min(c.x, min(c.y, c.z))) * s / range;
}

// Integer hash noise, the same as the editor's, so dissolve patterns match.
fn hash(v: u32) -> u32 {
    var x = v ^ (v >> 16u);
    x *= 0x7feb352du;
    x ^= x >> 15u;
    x *= 0x846ca68bu;
    return x ^ (x >> 16u);
}

fn noise(p: vec2<u32>, seed: u32) -> f32 {
    return f32(hash(p.x + hash(p.y + hash(seed)))) / 4294967296.0;
}

fn blend(b: vec3<f32>, s: vec3<f32>) -> vec3<f32> {
    switch mode.x {
        case 0u: { return s; }
        case 1u: { return b * s; }
        case 2u: { return b + s - b * s; }
        case 3u: { return min(b, s); }
        case 4u: { return max(b, s); }
        case 5u: { return abs(b - s); }
        case 6u: { return b + s - 2.0 * b * s; }
        case 7u: { return select(1.0 - 2.0 * (1.0 - b) * (1.0 - s), 2.0 * b * s, s <= vec3(0.5)); }
        case 8u: { return select(1.0 - 2.0 * (1.0 - b) * (1.0 - s), 2.0 * b * s, b <= vec3(0.5)); }
        case 9u: { return b + s - 1.0; }
        case 10u: { return burn(b, s); }
        case 11u: { return dodge(b, s); }
        case 12u: { return b - s; }
        case 13u: { return select(b / max(s, vec3(1e-6)), vec3(1.0), s <= vec3(0.0)); }
        case 14u: { return abs(b - s); }
        case 15u: { return b + 2.0 * s - 1.0; }
        case 16u: { return select(dodge(b, 2.0 * s - 1.0), burn(b, 2.0 * s), s < vec3(0.5)); }
        case 17u: { return select(max(b, 2.0 * s - 1.0), min(b, 2.0 * s), s < vec3(0.5)); }
        case 18u: { return step(vec3(0.9999), b + s); }
        case 19u: { return select(b, s, luma(s) < luma(b)); }
        case 20u: { return select(b, s, luma(s) > luma(b)); }
        case 27u: { return select(dodge(b, s), vec3(0.0), b <= vec3(0.0)); }
        case 28u: { return select(burn(b, s), vec3(1.0), b >= vec3(1.0)); }
        case 29u: { return soft_light(b, s); }
        case 32u: { return set_lum(set_sat(s, sat(b)), lum(b)); }
        case 33u: { return set_lum(set_sat(b, sat(s)), lum(b)); }
        case 34u: { return set_lum(s, lum(b)); }
        case 35u: { return set_lum(b, lum(s)); }
        default: { return s; }
    }
}

@fragment
fn fs(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(at.xy);
    let b = textureLoad(back, p, 0);
    let s = textureLoad(src, p, 0);
    let ab = b.a;
    var sa = s.a;
    // Dissolve replaces the source alpha with a per-pixel noise threshold.
    if mode.x == 36u || mode.x == 37u {
        let seed = select(0u, mode.y, mode.x == 37u);
        sa = select(0.0, 1.0, noise(vec2<u32>(p), seed) < s.a);
    }
    let union_a = sa + ab - sa * ab;
    switch mode.x {
        case 21u: { return vec4(b.rgb, 1.0) * (ab * sa); }
        case 22u: { return vec4(b.rgb, 1.0) * (ab * luma(s.rgb) * sa); }
        case 23u: { return vec4(b.rgb, 1.0) * (ab * (1.0 - sa)); }
        case 24u: { return vec4(b.rgb, 1.0) * (ab * (1.0 - luma(s.rgb) * sa)); }
        case 25u: {
            let a = min(1.0, ab + sa);
            return vec4(select(s.rgb, b.rgb, ab > 0.0) * a, a);
        }
        case 26u: { return vec4(min(b.rgb * ab + s.rgb * sa, vec3(union_a)), union_a); }
        case 30u, 31u: {
            let a = min(1.0, ab + sa);
            return vec4(min(b.rgb * ab + s.rgb * sa, vec3(a)), a);
        }
        default: {
            let mixed = clamp(blend(b.rgb, s.rgb), vec3(0.0), vec3(1.0));
            let rgb = (1.0 - sa) * ab * b.rgb + sa * (1.0 - ab) * s.rgb + sa * ab * mixed;
            return vec4(rgb, union_a);
        }
    }
}
