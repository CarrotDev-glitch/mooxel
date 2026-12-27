fn effect(uv: vec2<f32>) -> vec4<f32> {
    let a = vec4(p[2], p[3], p[4], p[5]);
    let step = 1.0 / size();
    // sharpen
    let c = t(uv);
    let d = step * a.y;
    let b = (t(uv + vec2(d.x, 0.0)) + t(uv - vec2(d.x, 0.0)) + t(uv + vec2(0.0, d.y)) + t(uv - vec2(0.0, d.y))) * 0.25;
    let r = clamp(c.rgb + (c.rgb - b.rgb) * a.x, vec3(0.0), vec3(1.0));
    return vec4(min(r, vec3(select(c.a, 1.0, c.a > 0.999))), c.a);
}
