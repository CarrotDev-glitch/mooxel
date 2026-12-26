struct Layer {
    bounds: vec4<f32>,
    turn: vec4<f32>,
    color: vec4<f32>,
}

struct Scene {
    count: vec4<f32>,
    layers: array<Layer, 16>,
}

@group(0) @binding(0) var<uniform> scene: Scene;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4(p * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    var out = vec4<f32>(0.0);
    for (var i = 0u; i < u32(scene.count.x); i++) {
        let l = scene.layers[i];
        let d = at.xy - l.bounds.xy;
        let c = l.turn.x;
        let s = l.turn.y;
        let local = vec2(c * d.x + s * d.y, c * d.y - s * d.x);
        let cover = clamp(l.bounds.zw - abs(local) + 0.5, vec2(0.0), vec2(1.0));
        let a = l.color.a * cover.x * cover.y;
        out = vec4(l.color.rgb * a, a) + out * (1.0 - a);
    }
    return out;
}
