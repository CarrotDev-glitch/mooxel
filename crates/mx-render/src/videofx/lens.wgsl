fn effect(uv: vec2<f32>) -> vec4<f32> {
    let a = vec4(p[2], p[3], p[4], p[5]);
    // lens distortion
    let aspect = size().x / size().y;
    let q = (uv - 0.5) * vec2(aspect, 1.0);
    let r2 = dot(q, q);
    let d = q * (1.0 + a.x * r2 + a.y * r2 * r2) / a.z;
    let s = d / vec2(aspect, 1.0) + 0.5;
    if s.x < 0.0 || s.y < 0.0 || s.x > 1.0 || s.y > 1.0 {
        return vec4(0.0);
    }
    return t(s);
}
