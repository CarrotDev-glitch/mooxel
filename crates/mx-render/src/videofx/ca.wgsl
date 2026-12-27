fn effect(uv: vec2<f32>) -> vec4<f32> {
    let a = vec4(p[2], p[3], p[4], p[5]);
    let step = 1.0 / size();
    // chromatic aberration
    let d = (uv - 0.5) * 2.0;
    let c = t(uv);
    let r = t(uv + d * a.x * step).r;
    let b = t(uv - d * a.x * step).b;
    return vec4(r, c.g, b, c.a);
}
