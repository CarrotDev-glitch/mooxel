// The editor's colour shader. `mx-color`'s `Prepared::apply` is its CPU twin; keep the two in step.
// p holds the uniforms in the order of `Uniforms::named`.
@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var<storage, read> p: array<f32>;
@group(0) @binding(2) var<storage, read> curves: array<f32>;
@group(0) @binding(3) var<storage, read> lut: array<f32>;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let q = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4(q * 2.0 - 1.0, 0.0, 1.0);
}

fn v3(i: u32) -> vec3<f32> {
    return vec3(p[i], p[i + 1u], p[i + 2u]);
}

fn v4(i: u32) -> vec4<f32> {
    return vec4(p[i], p[i + 1u], p[i + 2u], p[i + 3u]);
}

// Row-major matrix at `i` times `c`.
fn mv(i: u32, c: vec3<f32>) -> vec3<f32> {
    return vec3(dot(v3(i), c), dot(v3(i + 3u), c), dot(v3(i + 6u), c));
}

fn pow10(x: f32) -> f32 {
    return pow(10.0, x);
}

fn decode(curve: u32, x: f32) -> f32 {
    switch curve {
        case 0u: { return sign(x) * pow(abs(x), 2.4); }
        case 1u: {
            let a = abs(x);
            if a <= 0.04045 { return x / 12.92; }
            return sign(x) * pow((a + 0.055) / 1.055, 2.4);
        }
        case 2u: {
            if x >= 171.2102946929 / 1023.0 { return pow10((x * 1023.0 - 420.0) / 261.5) * 0.19 - 0.01; }
            return (x * 1023.0 - 95.0) * 0.01125 / (171.2102946929 - 95.0);
        }
        case 3u: {
            if x >= 0.181 { return pow10((x - 0.598206) / 0.241514) - 0.00873; }
            return (x - 0.125) / 5.6;
        }
        case 4u: {
            if x >= 5.367655 * 0.010591 + 0.092809 { return (pow10((x - 0.385537) / 0.247190) - 0.052272) / 5.555556; }
            return (x - 0.092809) / 5.367655;
        }
        case 5u: {
            let a = (262144.0 - 16.0) / 117.45;
            let b = (1023.0 - 95.0) / 1023.0;
            let c = 95.0 / 1023.0;
            if x >= 0.0 { return (exp2(14.0 * (x - c) / b + 6.0) - 64.0) / a; }
            let s = (7.0 * 0.69314718 * exp2(7.0 - 14.0 * c / b)) / (a * b);
            return x * s + (exp2(-14.0 * c / b + 6.0) - 64.0) / a;
        }
        case 6u: {
            let k = 0.092864125;
            if x >= k { return 0.9 * (pow10((x - k) / 0.24136077) - 1.0) / 87.099375; }
            return -0.9 * (pow10((k - x) / 0.24136077) - 1.0) / 87.099375;
        }
        case 7u: {
            if x < 0.097465473 { return -0.9 * (pow10((0.12783901 - x) / 0.36726845) - 1.0) / 14.98325; }
            if x <= 0.15277891 { return 0.9 * (x - 0.12512219) / 1.9754798; }
            return 0.9 * (pow10((x - 0.12240537) / 0.36726845) - 1.0) / 14.98325;
        }
        case 8u: {
            let bo = pow10((95.0 - 685.0) * 0.002 / 0.6);
            return (pow10((x * 1023.0 - 685.0) * 0.002 / 0.6) - bo) / (1.0 - bo);
        }
        case 9u: {
            if x < 0.0 { return x / 15.1927 - 0.01; }
            return (pow10(x / 0.224282) - 1.0) / 155.975327 - 0.01;
        }
        case 10u: {
            if x < 8.283611086999265 * 0.005 + 0.09246575342465753 { return (x - 0.09246575342465753) / 8.283611086999265; }
            return exp((x - 0.5300133039991964) / 0.08692876065491224) - 0.005494072432257808;
        }
        case 11u: {
            if x <= 0.02740668 { return x / 10.44426855; }
            return exp2(x / 0.07329248 - 7.0) - 0.0075;
        }
        case 12u: {
            if x <= 0.155251141552511 { return (x - 0.0729055341958355) / 10.5402377416545; }
            return exp2(x * 17.52 - 9.72);
        }
        case 13u: {
            let q = pow(max(x, 0.0), 1.0 / (2523.0 / 32.0));
            let n = max(q - 0.8359375, 0.0);
            return pow(n / (18.8515625 - 18.6875 * q), 1.0 / (2610.0 / 16384.0)) * (10000.0 / 203.0);
        }
        default: {
            let v = max(x, 0.0);
            let white = (exp((0.75 - 0.55991073) / 0.17883277) + 0.28466892) / 12.0;
            if v <= 0.5 { return v * v / 3.0 / white; }
            return (exp((v - 0.55991073) / 0.17883277) + 0.28466892) / 12.0 / white;
        }
    }
}

// Only the output and working curves are ever encoded.
fn encode(curve: u32, y: f32) -> f32 {
    switch curve {
        case 0u: { return sign(y) * pow(abs(y), 1.0 / 2.4); }
        case 1u: {
            let a = abs(y);
            if a <= 0.0031308 { return y * 12.92; }
            return sign(y) * (1.055 * pow(a, 1.0 / 2.4) - 0.055);
        }
        case 11u: {
            if y <= 0.00262409 { return y * 10.44426855; }
            return (log2(y + 0.0075) + 7.0) * 0.07329248;
        }
        default: {
            if y <= 0.0078125 { return 10.5402377416545 * y + 0.0729055341958355; }
            return (log2(y) + 9.72) / 17.52;
        }
    }
}

fn decode3(curve: u32, c: vec3<f32>) -> vec3<f32> {
    return vec3(decode(curve, c.x), decode(curve, c.y), decode(curve, c.z));
}

fn encode3(curve: u32, c: vec3<f32>) -> vec3<f32> {
    return vec3(encode(curve, c.x), encode(curve, c.y), encode(curve, c.z));
}

fn power(x: f32, e: f32) -> f32 {
    if x > 0.0 { return pow(x, e); }
    return min(x, 0.0);
}

fn primaries(input: vec3<f32>) -> vec3<f32> {
    var u = input;
    let yw = v3(63u);
    let b = v4(115u);
    if b.w > 0.5 {
        u = u * v3(102u) + v3(105u);
        let e = v3(108u);
        u = vec3(power(u.x, e.x), power(u.y, e.y), power(u.z, e.z));
        let y = dot(u, yw);
        u = y + (u - y) * p[16];
    }
    if b.y > 0.5 {
        u += v3(69u);
        let y = dot(u, yw);
        let x = v3(81u);
        let low = 1.0 - smoothstep(x.x - x.z, x.x + x.z, y);
        let high = smoothstep(x.y - x.z, x.y + x.z, y);
        let mid = max(0.0, 1.0 - low - high);
        u += v3(72u) * low;
        u *= 1.0 + (v3(75u) - 1.0) * high;
        let e = 1.0 / mix(vec3(1.0), v3(78u), mid);
        u = vec3(power(u.x, e.x), power(u.y, e.y), power(u.z, e.z));
    }
    if b.z > 0.5 {
        u = (u - p[8]) * p[9] + p[8];
        let y2 = dot(u, yw);
        u += 0.19 * p[111] * smoothstep(0.0, 0.3, y2) * (1.0 - smoothstep(0.3, 0.7, y2));
        let y3 = dot(u, yw);
        u += 0.19 * p[112] * smoothstep(0.3, 0.7, y3) * (1.0 - smoothstep(0.7, 1.0, y3));
        u = mv(45u, u);
        let y = dot(u, yw);
        let spread = max(u.x, max(u.y, u.z)) - min(u.x, min(u.y, u.z));
        let k = max(0.0, 1.0 + p[10]) * (1.0 + p[11] * (1.0 - clamp(spread * 2.0, 0.0, 1.0)));
        u = y + (u - y) * k;
    }
    return u;
}

fn rgb2hsv(c: vec3<f32>) -> vec3<f32> {
    let hi = max(c.x, max(c.y, c.z));
    let lo = min(c.x, min(c.y, c.z));
    let d = hi - lo;
    var h = 0.0;
    if d > 0.0 {
        if hi == c.x {
            h = (c.y - c.z) / d;
            h -= floor(h / 6.0) * 6.0;
        } else if hi == c.y {
            h = (c.z - c.x) / d + 2.0;
        } else {
            h = (c.x - c.y) / d + 4.0;
        }
    }
    var s = 0.0;
    if hi > 0.0 { s = d / hi; }
    return vec3(h / 6.0, s, hi);
}

fn hsv2rgb(c: vec3<f32>) -> vec3<f32> {
    let q = abs(fract(c.x + vec3(1.0, 2.0 / 3.0, 1.0 / 3.0)) * 6.0 - 3.0);
    return c.z * mix(vec3(1.0), clamp(q - 1.0, vec3(0.0), vec3(1.0)), c.y);
}

fn curve_at(value: f32, row: u32, channel: u32) -> f32 {
    let at = clamp(value, 0.0, 1.0) * 1023.0;
    let i = min(u32(at), 1022u);
    let base = (row * 1024u + i) * 4u + channel;
    return mix(curves[base], curves[base + 4u], at - f32(i));
}

fn lattice(i: u32) -> vec3<f32> {
    return vec3(lut[i * 4u], lut[i * 4u + 1u], lut[i * 4u + 2u]);
}

fn apply_lut(q: vec3<f32>) -> vec3<f32> {
    let n = u32(p[13]);
    let at = clamp(q, vec3(0.0), vec3(1.0)) * f32(n - 1u);
    let b = min(vec3<u32>(floor(at)), vec3(n - 2u));
    let f = at - vec3<f32>(b);
    if p[121] < 1.5 {
        return vec3(
            mix(lattice(b.x).x, lattice(b.x + 1u).x, f.x),
            mix(lattice(b.y).y, lattice(b.y + 1u).y, f.y),
            mix(lattice(b.z).z, lattice(b.z + 1u).z, f.z),
        );
    }
    // Tetrahedral: walk from the near corner to the far one, largest fraction first.
    let step = vec3(1u, n * n, n);
    var left = f;
    var index = b.y * n * n + b.z * n + b.x;
    var last = lattice(index);
    var sum = last;
    for (var k = 0u; k < 3u; k++) {
        var axis = 0u;
        if left.y > left[axis] { axis = 1u; }
        if left.z > left[axis] { axis = 2u; }
        index += step[axis];
        let next = lattice(index);
        sum += f[axis] * (next - last);
        last = next;
        // Not `left[axis] = -1.0`: FXC cannot write a vector element chosen at run time.
        left = select(left, vec3(-1.0), vec3(0u, 1u, 2u) == vec3(axis));
    }
    return sum;
}

fn band(x: f32, r: vec3<f32>) -> f32 {
    return smoothstep(r.x - r.z - 1e-4, r.x + 1e-4, x) * (1.0 - smoothstep(r.y - 1e-4, r.y + r.z + 1e-4, x));
}

fn grade(input: vec3<f32>) -> vec3<f32> {
    let source = decode3(u32(p[0]), input);
    let out = u32(p[2]);
    var lo: vec3<f32>;
    if p[14] > 0.5 {
        lo = mv(54u, source);
    } else {
        var ws = out;
        if p[1] == 1.0 { ws = 11u; }
        if p[1] == 2.0 { ws = 12u; }
        var lin = mv(18u, source) * p[6];
        if p[115] > 0.5 { lin = mv(36u, lin); }
        let u = primaries(encode3(ws, lin) / p[7]);
        lo = mv(27u, decode3(ws, min(u * p[7], vec3(p[15]))));
    }
    if p[3] > 0.5 {
        let m = max(lo.x, max(lo.y, lo.z));
        let k = p[4];
        if m > k {
            lo *= (k + (1.0 - k) * (1.0 - exp(-(m - k) / (1.0 - k)))) / m;
        }
    }
    let yo = v3(66u);
    if p[5] > 0.5 {
        let y = dot(lo, yo);
        let m = min(lo.x, min(lo.y, lo.z));
        if m < 0.0 && y > 0.0 {
            lo = y + (lo - y) * (y / (y - m));
        }
    }
    var c = encode3(out, lo);
    // Each stage works on the clamped colour and carries what lies outside 0..1 across.
    if p[119] > 0.5 {
        let cc = clamp(c, vec3(0.0), vec3(1.0));
        c = vec3(curve_at(cc.x, 0u, 0u), curve_at(cc.y, 0u, 1u), curve_at(cc.z, 0u, 2u)) + (c - cc);
    }
    if p[120] > 0.5 {
        let cc = clamp(c, vec3(0.0), vec3(1.0));
        var h = rgb2hsv(cc);
        let hh = curve_at(h.x, 1u, 0u);
        let hs = curve_at(h.x, 2u, 0u);
        let ls = curve_at(dot(cc, yo), 3u, 0u);
        h = vec3(fract(h.x + hh), clamp(h.y * hs * ls, 0.0, 1.0), h.z);
        c = hsv2rgb(h) + (c - cc);
    }
    if p[99] > 0.5 {
        let cc = clamp(c, vec3(0.0), vec3(1.0));
        let h = rgb2hsv(cc);
        let q = v3(90u);
        var d = abs(h.x * 360.0 - q.x);
        d = min(d, 360.0 - d);
        var m = (1.0 - smoothstep(q.y * 0.5, q.y * 0.5 + max(q.z, 0.001), d)) * band(h.y, v3(93u)) * band(dot(cc, yo), v3(96u));
        if p[100] > 0.5 { m = 1.0 - m; }
        let a = v4(123u);
        let s = vec3(fract(h.x + a.x / 360.0), clamp(h.y * (1.0 + a.y), 0.0, 1.0), max(0.0, h.z * (1.0 + a.z)));
        let sc = hsv2rgb(s) * vec3(1.0 + 0.3 * a.w, 1.0, 1.0 - 0.3 * a.w) + (c - cc);
        c = mix(c, sc, m);
    }
    if p[121] > 0.5 {
        let cc = clamp(c, vec3(0.0), vec3(1.0));
        let q = clamp((cc - v3(84u)) * v3(87u), vec3(0.0), vec3(1.0));
        c = mix(c, apply_lut(q) + (c - cc), p[122]);
    }
    return c;
}

// 1 inside the graded area. `uv` runs from the top left; sizes are fractions of the frame height.
fn window(uv: vec2<f32>, aspect: f32) -> f32 {
    let kind = p[17];
    if kind < 0.5 {
        return 1.0;
    }
    let at = v4(127u);
    let q = v4(131u);
    var d = (uv - at.xy) * vec2(aspect, 1.0);
    let cs = cos(q.x);
    let sn = sin(q.x);
    d = vec2(cs * d.x + sn * d.y, -sn * d.x + cs * d.y);
    var m: f32;
    if kind < 2.5 {
        var k = length(d / max(at.zw, vec2(1e-3)));
        if kind > 1.5 { k = max(abs(d.x) / max(at.z, 1e-3), abs(d.y) / max(at.w, 1e-3)); }
        m = 1.0 - smoothstep(1.0 - max(q.y, 0.002), 1.0, k);
    } else {
        m = 1.0 - smoothstep(-max(at.w, 1e-3), max(at.w, 1e-3), d.y);
    }
    if q.z > 0.5 { m = 1.0 - m; }
    return m * q.w;
}

@fragment
fn fs(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let s = textureLoad(src, vec2<i32>(at.xy), 0);
    let size = vec2<f32>(textureDimensions(src));
    let amount = p[12] * window(at.xy / size, size.x / size.y);
    return vec4(mix(s.rgb, grade(s.rgb), amount), s.a);
}
