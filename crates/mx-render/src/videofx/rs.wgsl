fn effect(uv: vec2<f32>) -> vec4<f32> {
    let a = vec4(p[2], p[3], p[4], p[5]);
    // rolling shutter
    return t(uv + vec2((uv.y - 0.5) * a.x, (uv.y - 0.5) * a.y));
}
