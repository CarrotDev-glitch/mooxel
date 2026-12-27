fn effect(uv: vec2<f32>) -> vec4<f32> {
    let a = vec4(p[2], p[3], p[4], p[5]);
    // grain
    let c = t(uv);
    let cell = floor(uv * size() / max(a.y, 1.0));
    let n = hash(cell + p[1]) + hash(cell * 1.7 + p[1] * 3.1) - 1.0;
    let y = dot(c.rgb, W) / max(c.a, 1e-3);
    let resp = mix(1.0, 1.0 - abs(2.0 * clamp(y, 0.0, 1.0) - 1.0), a.z);
    return vec4(clamp(c.rgb + n * a.x * resp * c.a, vec3(0.0), vec3(c.a)), c.a);
}
