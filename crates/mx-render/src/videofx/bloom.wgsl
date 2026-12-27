fn effect(uv: vec2<f32>) -> vec4<f32> {
    let a = vec4(p[2], p[3], p[4], p[5]);
    let step = 1.0 / size();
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
