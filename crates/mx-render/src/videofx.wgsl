// The editor's video effect shaders. Input and output hold straight alpha; effects work premultiplied, as the
// editor's textures are. `uv` runs from the top left.
@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var region_mask: texture_2d<f32>;
@group(0) @binding(2) var<storage, read> p: array<f32>;
// p: 0 kind, 1 seed, 2..6 uA, 6..10 uB, 10 region type, 11 invert, 12 feather, 13 strength, 14..18 region box,
// 18..21 luma range, 21..30 homography rows, 30..33 key colour.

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

fn effect(kind: u32, uv: vec2<f32>) -> vec4<f32> {
    let a = vec4(p[2], p[3], p[4], p[5]);
    let step = 1.0 / size();
    if kind == 3u {
        // blur
        if a.x < 0.01 {
            return t(uv);
        }
        var s = vec4(0.0);
        var w = 0.0;
        if a.z > 0.5 {
            let d = vec2(cos(a.y), -sin(a.y)) * a.x * step;
            for (var i = -12; i <= 12; i++) {
                let k = f32(i) / 12.0;
                let wt = exp(-k * k * 2.0);
                s += t(uv + d * k) * wt;
                w += wt;
            }
        } else {
            for (var i = 0; i < 32; i++) {
                let o = disc(i, 32.0);
                let wt = exp(-o.z * o.z * 2.0);
                s += t(uv + o.xy * a.x * step) * wt;
                w += wt;
            }
        }
        return s / w;
    }
    if kind == 4u {
        // sharpen
        let c = t(uv);
        let d = step * a.y;
        let b = (t(uv + vec2(d.x, 0.0)) + t(uv - vec2(d.x, 0.0)) + t(uv + vec2(0.0, d.y)) + t(uv - vec2(0.0, d.y))) * 0.25;
        let r = clamp(c.rgb + (c.rgb - b.rgb) * a.x, vec3(0.0), vec3(1.0));
        return vec4(min(r, vec3(select(c.a, 1.0, c.a > 0.999))), c.a);
    }
    if kind == 5u {
        // denoise
        let c = t(uv);
        var sg = max(0.02, a.x * 0.25);
        sg *= sg;
        var s = c;
        var w = 1.0;
        let d = step * a.y;
        for (var j = -2; j <= 2; j++) {
            for (var i = -2; i <= 2; i++) {
                if i == 0 && j == 0 {
                    continue;
                }
                let n = t(uv + vec2(f32(i), f32(j)) * d);
                let dd = n.rgb - c.rgb;
                let wt = exp(-dot(dd, dd) / (2.0 * sg)) * exp(-f32(i * i + j * j) / 8.0);
                s += n * wt;
                w += wt;
            }
        }
        return s / w;
    }
    if kind == 6u {
        // grain
        let c = t(uv);
        let cell = floor(uv * size() / max(a.y, 1.0));
        let n = hash(cell + p[1]) + hash(cell * 1.7 + p[1] * 3.1) - 1.0;
        let y = dot(c.rgb, W) / max(c.a, 1e-3);
        let resp = mix(1.0, 1.0 - abs(2.0 * clamp(y, 0.0, 1.0) - 1.0), a.z);
        return vec4(clamp(c.rgb + n * a.x * resp * c.a, vec3(0.0), vec3(c.a)), c.a);
    }
    if kind == 7u {
        // glow
        let c = t(uv);
        var acc = vec3(0.0);
        var w = 0.0;
        for (var i = 0; i < 32; i++) {
            let o = disc(i, 32.0);
            let n = t(uv + o.xy * a.y * step);
            let b = max(n.rgb - a.x * n.a, vec3(0.0)) / max(1.0 - a.x, 0.05);
            let wt = exp(-o.z * o.z * 2.0);
            acc += b * wt;
            w += wt;
        }
        let g = acc / w * a.z;
        return vec4(min(c.rgb + g, vec3(1.0)), max(c.a, min(1.0, max(g.r, max(g.g, g.b)))));
    }
    if kind == 8u {
        // bloom: a = threshold, knee, radius, amount
        let c = t(uv);
        var acc = vec3(0.0);
        var w = 0.0;
        let kn = a.y * 0.3 + 1e-3;
        for (var i = 0; i < 40; i++) {
            let o = disc(i, 40.0);
            let n = t(uv + o.xy * a.z * step);
            let m = max(n.r, max(n.g, n.b)) / max(n.a, 1e-3);
            let s = smoothstep(a.x - kn, a.x + kn, m);
            let wt = exp(-o.z * o.z * 2.5);
            acc += n.rgb * s * wt;
            w += wt;
        }
        let g = acc / w * a.w;
        let add = min(c.rgb + g, vec3(c.a));
        let scr = c.rgb + g * max(vec3(c.a) - c.rgb, vec3(0.0));
        let o3 = mix(add, min(scr, vec3(max(c.a, 1.0))), p[6]);
        return vec4(o3, max(c.a, min(1.0, max(g.r, max(g.g, g.b)))));
    }
    if kind == 9u {
        // halation
        let c = t(uv);
        var acc = vec3(0.0);
        var w = 0.0;
        let tint = mix(vec3(1.0), vec3(1.0, 0.30, 0.10), a.w);
        for (var i = 0; i < 40; i++) {
            let o = disc(i, 40.0);
            let n = t(uv + o.xy * a.y * step);
            let b = max(n.rgb - a.x * n.a, vec3(0.0)) / max(1.0 - a.x, 0.05);
            let wt = exp(-o.z * o.z * 1.2);
            acc += b * wt;
            w += wt;
        }
        let g = acc / w * a.z * tint;
        let scr = c.rgb + g * max(vec3(c.a) - c.rgb, vec3(0.0));
        return vec4(min(scr, vec3(max(c.a, 1.0))), max(c.a, min(1.0, max(g.r, max(g.g, g.b)))));
    }
    if kind == 10u {
        // vignette: a = amount, size, softness, roundness
        let c = t(uv);
        var q = (uv - 0.5) * 2.0;
        q.x *= mix(1.0, size().x / size().y, a.w);
        let v = smoothstep(a.y, a.y + a.z + 1e-3, length(q) * 0.7071);
        return vec4(clamp(c.rgb * (1.0 - a.x * v), vec3(0.0), vec3(1.0)), c.a);
    }
    if kind == 11u {
        // lens distortion
        let aspect = size().x / size().y;
        let q = (uv - 0.5) * vec2(aspect, 1.0);
        let r2 = dot(q, q);
        let d = q * (1.0 + a.x * r2 + a.y * r2 * r2) / a.z;
        let s = d / vec2(aspect, 1.0) + 0.5;
        if s.x < 0.0 || s.y < 0.0 || s.x > 1.0 || s.y > 1.0 {
            return vec4(0.0);
        }
        return t(s);
    }
    if kind == 12u {
        // chromatic aberration
        let d = (uv - 0.5) * 2.0;
        let c = t(uv);
        let r = t(uv + d * a.x * step).r;
        let b = t(uv - d * a.x * step).b;
        return vec4(r, c.g, b, c.a);
    }
    if kind == 13u {
        // mosaic
        let sz = max(a.x, 1.0);
        return t((floor(uv * size() / sz) + 0.5) * sz / size());
    }
    // rolling shutter
    return t(uv + vec2((uv.y - 0.5) * a.x, (uv.y - 0.5) * a.y));
}

fn region(uv: vec2<f32>, b: vec4<f32>) -> f32 {
    var m = 1.0;
    let kind = u32(p[10]);
    let fe = p[12] * 0.25 + 1e-4;
    let centre = vec2(p[14], p[15]);
    let extent = vec2(p[16], p[17]);
    if kind == 1u {
        let q = abs(uv - centre) - extent * 0.5;
        let sd = length(max(q, vec2(0.0))) + min(max(q.x, q.y), 0.0);
        m = 1.0 - smoothstep(-fe, fe, sd);
    } else if kind == 2u {
        let hw = max(extent * 0.5, vec2(1e-4));
        let sd = (length((uv - centre) / hw) - 1.0) * min(hw.x, hw.y);
        m = 1.0 - smoothstep(-fe, fe, sd);
    } else if kind == 3u {
        let y = dot(b.rgb / max(b.a, 1e-3), W);
        m = smoothstep(p[18] - p[20] - 1e-4, p[18] + 1e-4, y) * (1.0 - smoothstep(p[19] - 1e-4, p[19] + p[20] + 1e-4, y));
    } else if kind == 4u {
        let n = vec2<f32>(textureDimensions(region_mask));
        m = textureLoad(region_mask, vec2<i32>(min(uv * n, n - 1.0)), 0).a;
    }
    if p[11] > 0.5 {
        m = 1.0 - m;
    }
    return m * p[13];
}

fn unpremultiply(c: vec4<f32>) -> vec4<f32> {
    if c.a <= 0.0 {
        return vec4(0.0);
    }
    return vec4(min(c.rgb / c.a, vec3(1.0)), c.a);
}

@fragment
fn fs(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let uv = at.xy / size();
    let kind = u32(p[0]);
    let a = vec4(p[2], p[3], p[4], p[5]);
    let key = vec3(p[30], p[31], p[32]);
    let q = vec2<i32>(at.xy);
    if kind == 0u {
        // Key: a = luma?, similarity, smoothness, spill; p[6..9] = low, high, softness; p[9] = invert.
        let s = raw(q);
        var c = s.rgb;
        var keep = 0.0;
        if a.x < 0.5 {
            let d = distance(cbcr(c), cbcr(key));
            keep = smoothstep(a.y * 0.5, a.y * 0.5 + a.z * 0.5 + 1e-4, d);
        } else {
            let y = dot(c, W);
            keep = smoothstep(p[6] - p[8] - 1e-4, p[6] + 1e-4, y) * (1.0 - smoothstep(p[7] - 1e-4, p[7] + p[8] + 1e-4, y));
        }
        if p[9] > 0.5 {
            keep = 1.0 - keep;
        }
        if a.x < 0.5 && a.w > 0.0 {
            let m = vec3(
                f32(key.r >= max(key.g, key.b)),
                f32(key.g > key.r && key.g >= key.b),
                f32(key.b > key.r && key.b > key.g),
            );
            let other = (dot(c, vec3(1.0)) - dot(c, m)) * 0.5;
            let spill = max(0.0, dot(c, m) - other);
            c -= m * spill * a.w;
        }
        return vec4(c, s.a * keep);
    }
    if kind == 1u {
        // Shrink or grow the matte.
        let s = raw(q);
        let r = abs(a.x);
        var m = s.a;
        for (var ring = 1; ring <= 2; ring++) {
            for (var i = 0; i < 8; i++) {
                let an = f32(i) * 0.785398;
                let n = bilinear(uv + vec2(cos(an), sin(an)) * r * f32(ring) * 0.5 / size(), true).a;
                m = select(max(m, n), min(m, n), a.x > 0.0);
            }
        }
        return vec4(s.rgb, m);
    }
    if kind == 2u {
        // Feather the matte.
        let s = raw(q);
        var acc = 0.0;
        var w = 0.0;
        for (var i = 0; i < 24; i++) {
            let o = disc(i, 24.0);
            let wt = exp(-o.z * o.z * 2.0);
            acc += bilinear(uv + o.xy * a.x / size(), true).a * wt;
            w += wt;
        }
        return vec4(s.rgb, acc / w);
    }
    if kind == 15u {
        // Clip transform: a = zoom, pan x, pan y, rotation; p[6..10] = crop.
        let h = vec3(uv, 1.0);
        let v = vec3(
            dot(vec3(p[21], p[22], p[23]), h),
            dot(vec3(p[24], p[25], p[26]), h),
            dot(vec3(p[27], p[28], p[29]), h),
        );
        let pin = v.xy / select(v.z, 1e-5, abs(v.z) < 1e-5);
        let aspect = size().x / size().y;
        var d = pin - 0.5 - a.yz;
        d.x *= aspect;
        let cs = cos(a.w);
        let sn = sin(a.w);
        d = vec2(cs * d.x + sn * d.y, -sn * d.x + cs * d.y);
        d /= max(a.x, 1e-3);
        d.x /= aspect;
        let s = d + 0.5;
        if s.x < p[6] || s.x > 1.0 - p[8] || s.y < p[7] || s.y > 1.0 - p[9] || any(s < vec2(0.0)) || any(s > vec2(1.0)) {
            return vec4(0.0);
        }
        return unpremultiply(t(s));
    }
    var e = effect(kind, uv);
    if p[10] > 0.5 {
        let b = t(uv);
        e = mix(b, e, region(uv, b));
    }
    return unpremultiply(e);
}
