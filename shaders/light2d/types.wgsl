// light2d/types.wgsl — GPU 2D light data structures.
//
// Must match `GpuLight2D` in `crates/acacia-light2d/src/light_buffer.rs`.

const LIGHT_2D_TYPE_AMBIENT: f32 = 0.0;
const LIGHT_2D_TYPE_DIRECTIONAL: f32 = 1.0;
const LIGHT_2D_TYPE_POINT: f32 = 2.0;

struct GpuLight2D {
    position_range:  vec4<f32>,  // xy = world position (point), z = 0, w = radius
    direction_type:  vec4<f32>,  // xy = normalized direction (directional), z = 0, w = type
    color_intensity: vec4<f32>,  // xyz = color (linear RGB), w = intensity
    spot_angles:     vec4<f32>,  // falloff / shadow metadata; zero in Phase 2
};

struct LightBuffer2D {
    count: u32,
    _pad0: u32,
    _pad1: u32,
    _pad2: u32,
    lights: array<GpuLight2D, 256>,
};

@group(1) @binding(0)
var<storage, read> light_buffer: LightBuffer2D;
