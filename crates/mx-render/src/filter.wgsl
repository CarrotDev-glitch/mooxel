@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var<storage, read> p: array<f32>;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4(p * 2.0 - 1.0, 0.0, 1.0);
}

// p[0] is the number of steps, then (kind, amount) pairs. Matrices are those of CSS Filter Effects.
fn apply(kind: u32, v: f32, c: vec3<f32>) -> vec3<f32> {
    switch kind {
        case 0u: { return c * v; }
        case 1u: { return (c - 0.5) * v + 0.5; }
        case 2u: {
            let l = dot(c, vec3(0.213, 0.715, 0.072));
            return l + (c - l) * v;
        }
        case 3u: {
            let g = dot(c, vec3(0.2126, 0.7152, 0.0722));
            return mix(c, vec3(g), min(v, 1.0));
        }
        case 4u: {
            let s = vec3(
                dot(c, vec3(0.393, 0.769, 0.189)),
                dot(c, vec3(0.349, 0.686, 0.168)),
                dot(c, vec3(0.272, 0.534, 0.131)),
            );
            return mix(c, s, min(v, 1.0));
        }
        case 5u: { return mix(c, 1.0 - c, min(v, 1.0)); }
        default: {
            let cs = cos(radians(v));
            let sn = sin(radians(v));
            return vec3(
                dot(c, vec3(0.213 + 0.787 * cs - 0.213 * sn, 0.715 - 0.715 * cs - 0.715 * sn, 0.072 - 0.072 * cs + 0.928 * sn)),
                dot(c, vec3(0.213 - 0.213 * cs + 0.143 * sn, 0.715 + 0.285 * cs + 0.140 * sn, 0.072 - 0.072 * cs - 0.283 * sn)),
                dot(c, vec3(0.213 - 0.213 * cs - 0.787 * sn, 0.715 - 0.715 * cs + 0.715 * sn, 0.072 + 0.928 * cs + 0.072 * sn)),
            );
        }
    }
}

@fragment
fn fs(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let s = textureLoad(src, vec2<i32>(at.xy), 0);
    var c = s.rgb;
    for (var i = 0u; i < u32(p[0]); i++) {
        c = clamp(apply(u32(p[1u + 2u * i]), p[2u + 2u * i], c), vec3(0.0), vec3(1.0));
    }
    return vec4(c, s.a);
}
