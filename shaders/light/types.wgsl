// light/types.wgsl - GPU light data structures for the lighting pipeline

const LIGHT_FLAG_CASTS_SHADOWS: u32 = 1u;
const LIGHT_FLAG_CONTACT_SHADOWS: u32 = 2u;
const LIGHT_PARAM_NONE: u32 = 0xffffffffu;

// Lighting ABI revision 2 (96 bytes). Types: 0 directional, 1 point,
// 2 spot, 3 rect, 4 disc. Rect and disc lights face direction_type.xyz,
// have range 0 and carry luminance (nits) in color_intensity.w.
struct GpuLight3D {
    position_range:  vec4<f32>,   // xyz = position, w = range (0 for directional and area)
    direction_type:  vec4<f32>,   // xyz = direction (area: normal), w = type
    color_intensity: vec4<f32>,   // xyz = color (linear), w = intensity
    spot_angles:     vec4<f32>,   // x = cos(inner), y = cos(outer), z = first shadow slot, w = slot count
    // w = source size: angular radius (radians) for directional, radius
    // for point and spot, half height for rect, radius for disc. xyz =
    // the area light's local +X axis scaled by its half width or radius.
    shape:           vec4<f32>,
    // x = LIGHT_FLAG_* bits, y = contact shadow mask bit, z = atmosphere
    // role (0 none, 1 primary, 2 secondary), w = cookie; LIGHT_PARAM_NONE
    // when unset.
    params:          vec4<u32>,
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
