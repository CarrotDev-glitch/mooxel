@group(0) @binding(1) var<storage, read> p: array<f32>;

@fragment
fn fs(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let uv = at.xy / size();
    let a = vec4(p[2], p[3], p[4], p[5]);
    let q = vec2<i32>(at.xy);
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
