@group(0) @binding(1) var region_mask: texture_2d<f32>;
@group(0) @binding(2) var<storage, read> p: array<f32>;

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

@fragment
fn fs(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let uv = at.xy / size();
    var e = effect(uv);
    if p[10] > 0.5 {
        let b = t(uv);
        e = mix(b, e, region(uv, b));
    }
    return unpremultiply(e);
}
