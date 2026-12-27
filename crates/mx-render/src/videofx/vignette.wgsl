fn effect(uv: vec2<f32>) -> vec4<f32> {
    let a = vec4(p[2], p[3], p[4], p[5]);
    // vignette: a = amount, size, softness, roundness
    let c = t(uv);
    var q = (uv - 0.5) * 2.0;
    q.x *= mix(1.0, size().x / size().y, a.w);
    let v = smoothstep(a.y, a.y + a.z + 1e-3, length(q) * 0.7071);
    return vec4(clamp(c.rgb * (1.0 - a.x * v), vec3(0.0), vec3(1.0)), c.a);
}
