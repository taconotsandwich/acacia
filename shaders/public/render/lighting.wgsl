// Stable project lighting ABI. The storage layout matches Acacia's prepared
// forward light buffer; helpers keep its representation out of authored code.

const ACACIA_LIGHTING_ABI_REVISION: u32 = 1u;
const ACACIA_MAX_FORWARD_LIGHTS: u32 = 256u;

struct AcaciaGpuLight {
    position_range: vec4<f32>,
    direction_type: vec4<f32>,
    color_intensity: vec4<f32>,
    spot_angles: vec4<f32>,
};

struct AcaciaLightBuffer {
    count: u32,
    _padding0: u32,
    _padding1: u32,
    _padding2: u32,
    lights: array<AcaciaGpuLight, ACACIA_MAX_FORWARD_LIGHTS>,
};

struct AcaciaDirectionalLightSample {
    direction: vec3<f32>,
    weight: f32,
    color: vec3<f32>,
    intensity: f32,
};

@group(1) @binding(0)
var<storage, read> acacia_light_buffer: AcaciaLightBuffer;

fn acacia_primary_directional_light() -> AcaciaDirectionalLightSample {
    var sample: AcaciaDirectionalLightSample;
    sample.direction = vec3<f32>(0.0, 1.0, 0.0);
    sample.weight = 0.0;
    sample.color = vec3<f32>(1.0);
    sample.intensity = 0.0;
    if (
        acacia_light_buffer.count > 0u
        && acacia_light_buffer.lights[0u].direction_type.w == 0.0
    ) {
        let light = acacia_light_buffer.lights[0u];
        sample.direction = normalize(-light.direction_type.xyz);
        sample.weight = 1.0;
        sample.color = light.color_intensity.xyz;
        sample.intensity = light.color_intensity.w;
    }
    return sample;
}
