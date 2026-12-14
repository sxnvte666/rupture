// Camera motion blur by depth reprojection (GPU Gems 3, ch. 27): each pixel's depth is
// projected into the previous frame and the colour is averaged along the screen-space path.

@group(0) @binding(0) var scene: texture_2d<f32>;
@group(0) @binding(1) var depth: texture_depth_2d;
@group(0) @binding(2) var linear_sampler: sampler;
@group(0) @binding(3) var<uniform> blur: Blur;

struct Blur {
    // This frame's clip space to the previous frame's clip space.
    reproject: mat4x4<f32>,
    // x: shutter scale, y: longest streak in uv, z: frame index for the noise.
    params: vec4<f32>,
}

const MIN_SAMPLES: f32 = 4.0;
const MAX_SAMPLES: f32 = 16.0;
// Streaks shorter than this many pixels are skipped, so a still camera stays exact.
const DEADZONE_PIXELS: f32 = 0.5;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn fullscreen(@builtin(vertex_index) index: u32) -> VertexOutput {
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return VertexOutput(vec4<f32>(uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0), uv);
}

// Nearest depth of the pixel and its four neighbours, so silhouettes don't take the
// background's velocity and leave a halo.
fn nearest_depth(pixel: vec2<i32>, size: vec2<i32>) -> f32 {
    let top = size - vec2<i32>(1, 1);
    var d = textureLoad(depth, pixel, 0);
    d = min(d, textureLoad(depth, clamp(pixel + vec2<i32>(1, 0), vec2<i32>(0), top), 0));
    d = min(d, textureLoad(depth, clamp(pixel - vec2<i32>(1, 0), vec2<i32>(0), top), 0));
    d = min(d, textureLoad(depth, clamp(pixel + vec2<i32>(0, 1), vec2<i32>(0), top), 0));
    d = min(d, textureLoad(depth, clamp(pixel - vec2<i32>(0, 1), vec2<i32>(0), top), 0));
    return d;
}

// Interleaved gradient noise (Jimenez): breaks sample banding into fine noise.
fn noise(position: vec2<f32>, frame: f32) -> f32 {
    let p = position + 5.588238 * frame;
    return fract(52.9829189 * fract(dot(p, vec2<f32>(0.06711056, 0.00583715))));
}

@fragment
fn velocity(input: VertexOutput) -> @location(0) vec4<f32> {
    let colour = textureSampleLevel(scene, linear_sampler, input.uv, 0.0);
    let size = vec2<i32>(textureDimensions(depth));
    let pixel = clamp(vec2<i32>(input.uv * vec2<f32>(size)), vec2<i32>(0), size - vec2<i32>(1, 1));
    let ndc = vec2<f32>(input.uv.x * 2.0 - 1.0, 1.0 - input.uv.y * 2.0);
    let before = blur.reproject * vec4<f32>(ndc, nearest_depth(pixel, size), 1.0);
    if before.w <= 0.0 {
        return colour;
    }
    let before_uv = vec2<f32>(before.x, -before.y) / before.w * 0.5 + 0.5;
    var v = (input.uv - before_uv) * blur.params.x;
    let screen = f32(max(size.x, size.y));
    let length_uv = length(v);
    if length_uv * screen < DEADZONE_PIXELS {
        return colour;
    }
    if length_uv > blur.params.y {
        v *= blur.params.y / length_uv;
    }
    let pixels = min(length_uv, blur.params.y) * screen;
    let n = clamp(ceil(pixels * 0.5), MIN_SAMPLES, MAX_SAMPLES);
    let jitter = noise(input.position.xy, blur.params.z);
    var sum = vec3<f32>(0.0);
    var weights = 0.0;
    for (var i = 0.0; i < n; i += 1.0) {
        let t = (i + jitter) / n - 0.5;
        let w = 1.0 - 2.0 * abs(t) + 0.001;
        let s = textureSampleLevel(scene, linear_sampler, clamp(input.uv + v * t, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).rgb;
        // Squared average: a cheap stand-in for averaging in linear light.
        sum += s * s * w;
        weights += w;
    }
    return vec4<f32>(sqrt(sum / weights), 1.0);
}
