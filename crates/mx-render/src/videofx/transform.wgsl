@group(0) @binding(1) var<storage, read> p: array<f32>;

@fragment
fn fs(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let uv = at.xy / size();
    let a = vec4(p[2], p[3], p[4], p[5]);
    // Clip transform: a = zoom, pan x, pan y, rotation; p[6..10] = crop.
    let h = vec3(uv, 1.0);
    let v = vec3(
        dot(vec3(p[21], p[22], p[23]), h),
        dot(vec3(p[24], p[25], p[26]), h),
        dot(vec3(p[27], p[28], p[29]), h),
    );
    let pin = v.xy / select(v.z, 1e-5, abs(v.z) < 1e-5);
    let aspect = size().x / size().y;
    var d = pin - 0.5 - a.yz;
    d.x *= aspect;
    let cs = cos(a.w);
    let sn = sin(a.w);
    d = vec2(cs * d.x + sn * d.y, -sn * d.x + cs * d.y);
    d /= max(a.x, 1e-3);
    d.x /= aspect;
    let s = d + 0.5;
    if s.x < p[6] || s.x > 1.0 - p[8] || s.y < p[7] || s.y > 1.0 - p[9] || any(s < vec2(0.0)) || any(s > vec2(1.0)) {
        return vec4(0.0);
    }
    return unpremultiply(t(s));
}
