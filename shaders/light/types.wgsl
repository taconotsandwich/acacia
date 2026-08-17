// light/types.wgsl - GPU light data structures for the lighting pipeline

struct GpuLight3D {
    position_range:  vec4<f32>,   // xyz = position, w = range (0 for directional)
    direction_type:  vec4<f32>,   // xyz = direction, w = type (0=dir, 1=point, 2=spot)
    color_intensity: vec4<f32>,   // xyz = color (linear), w = intensity
    spot_angles:     vec4<f32>,   // x = cos(inner), y = cos(outer), zw = unused
};

struct LightBuffer3D {
    count: u32,
    _pad0: u32,
    _pad1: u32,
    _pad2: u32,
    lights: array<GpuLight3D, 256>,
};

@group(1) @binding(0)
var<storage, read> light_buffer: LightBuffer3D;
