fn effect(uv: vec2<f32>) -> vec4<f32> {
    let a = vec4(p[2], p[3], p[4], p[5]);
    // mosaic
    let sz = max(a.x, 1.0);
    return t((floor(uv * size() / sz) + 0.5) * sz / size());
}
