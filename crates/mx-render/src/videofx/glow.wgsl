fn effect(uv: vec2<f32>) -> vec4<f32> {
    let a = vec4(p[2], p[3], p[4], p[5]);
    let step = 1.0 / size();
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
