@group(0) @binding(1) var<storage, read> p: array<f32>;

@fragment
fn fs(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let uv = at.xy / size();
    let a = vec4(p[2], p[3], p[4], p[5]);
    let q = vec2<i32>(at.xy);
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
