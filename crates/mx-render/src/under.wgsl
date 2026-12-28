@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var other: texture_2d<f32>;
@group(0) @binding(2) var<storage, read> p: array<f32>;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4(p * 2.0 - 1.0, 0.0, 1.0);
}

// `src` over `other`, straight alpha in and out. `p` is not used but must be bound.
@fragment
fn fs(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let top = textureLoad(src, vec2<i32>(at.xy), 0);
    let low = textureLoad(other, vec2<i32>(at.xy), 0);
    let behind = low.a * (1.0 - top.a);
    let a = top.a + behind;
    if a <= p[0] {
        return vec4(0.0);
    }
    return vec4((top.rgb * top.a + low.rgb * behind) / a, a);
}
