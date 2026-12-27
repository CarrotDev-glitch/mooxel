fn effect(uv: vec2<f32>) -> vec4<f32> {
    let a = vec4(p[2], p[3], p[4], p[5]);
    let step = 1.0 / size();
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
