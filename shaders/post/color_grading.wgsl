// post/color_grading.wgsl - HDR exposure and color grading

struct FullscreenOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32) -> FullscreenOutput {
    var out: FullscreenOutput;
    let x = f32(i32(vertex_index & 1u) * 4 - 1);
    let y = f32(i32(vertex_index & 2u) * 2 - 1);
    out.position = vec4<f32>(x, y, 0.0, 1.0);
    out.uv = vec2<f32>((x + 1.0) * 0.5, (1.0 - y) * 0.5);
    return out;
}

struct ColorGradingParams {
    post_exposure: f32,
    contrast: f32,
    saturation: f32,
    temperature: f32,
    tint: f32,
    pad0: f32,
    pad1: f32,
    pad2: f32,
};

@group(0) @binding(0) var hdr_texture: texture_2d<f32>;
@group(0) @binding(1) var hdr_sampler: sampler;
@group(0) @binding(2) var<uniform> params: ColorGradingParams;

fn apply_color_grading(color: vec3<f32>) -> vec3<f32> {
    var graded = max(color, vec3<f32>(0.0)) * exp2(params.post_exposure);

    let temperature_balance = vec3<f32>(
        1.0 + params.temperature * 0.12,
        1.0 + params.tint * 0.08,
        1.0 - params.temperature * 0.12,
    );
    graded *= max(temperature_balance, vec3<f32>(0.0));

    let pivot = vec3<f32>(0.18);
    graded = max((graded - pivot) * params.contrast + pivot, vec3<f32>(0.0));

    let luminance = dot(graded, vec3<f32>(0.2126, 0.7152, 0.0722));
    graded = mix(vec3<f32>(luminance), graded, params.saturation);

    return max(graded, vec3<f32>(0.0));
}

@fragment
fn fs_grade(in: FullscreenOutput) -> @location(0) vec4<f32> {
    let hdr = textureSample(hdr_texture, hdr_sampler, in.uv);
    return vec4<f32>(apply_color_grading(hdr.rgb), hdr.a);
}

@fragment
fn fs_copy(in: FullscreenOutput) -> @location(0) vec4<f32> {
    return textureSample(hdr_texture, hdr_sampler, in.uv);
}
