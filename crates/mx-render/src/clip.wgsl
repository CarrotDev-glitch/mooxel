// Cuts a media box to its rounded corners or ellipse, smoothing the edge over one pixel.
// p: 0 box x in the frame, 1 box y, 2 width, 3 height, 4..7 corner radii (top left, then clockwise), 8 ellipse.
@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var<storage, read> p: array<f32>;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4(p * 2.0 - 1.0, 0.0, 1.0);
}

fn coverage(at: vec2<f32>) -> f32 {
    let half = vec2(p[2], p[3]) * 0.5;
    let q = at - vec2(p[0], p[1]) - half;
    if p[8] > 0.0 {
        let r = length(q / half);
        return clamp(0.5 - (r - 1.0) * min(half.x, half.y), 0.0, 1.0);
    }
    var radius = p[4];
    if q.x >= 0.0 {
        radius = p[5];
    }
    if q.y >= 0.0 {
        radius = select(p[7], p[6], q.x >= 0.0);
    }
    let d = abs(q) - half + radius;
    let distance = length(max(d, vec2(0.0))) + min(max(d.x, d.y), 0.0) - radius;
    return clamp(0.5 - distance, 0.0, 1.0);
}

@fragment
fn fs(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let c = textureLoad(src, vec2<i32>(at.xy), 0);
    let a = c.a * coverage(at.xy);
    // Below half a level the pixel is empty, and an empty pixel has no colour.
    if a < 0.5 / 255.0 {
        return vec4(0.0);
    }
    return vec4(c.rgb, a);
}
