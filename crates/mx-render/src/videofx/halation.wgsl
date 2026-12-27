fn effect(uv: vec2<f32>) -> vec4<f32> {
    let a = vec4(p[2], p[3], p[4], p[5]);
    let step = 1.0 / size();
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
