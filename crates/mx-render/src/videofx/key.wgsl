@group(0) @binding(1) var<storage, read> p: array<f32>;

@fragment
fn fs(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let a = vec4(p[2], p[3], p[4], p[5]);
    let key = vec3(p[30], p[31], p[32]);
    let q = vec2<i32>(at.xy);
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
