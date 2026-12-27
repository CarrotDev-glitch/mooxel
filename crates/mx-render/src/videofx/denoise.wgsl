fn effect(uv: vec2<f32>) -> vec4<f32> {
    let a = vec4(p[2], p[3], p[4], p[5]);
    let step = 1.0 / size();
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
