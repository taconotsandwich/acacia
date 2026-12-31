// light/data.wgsl - GPU light data structures for the lighting pipeline

const LIGHT_FLAG_CASTS_SHADOWS: u32 = 1u;
const LIGHT_FLAG_CONTACT_SHADOWS: u32 = 2u;
const LIGHT_FLAG_CLOUD_SHADOW: u32 = 4u;
const LIGHT_PARAM_NONE: u32 = 0xffffffffu;
const MAX_LIGHT_COOKIE_SLOTS: u32 = 256u;

// Lighting ABI (112 bytes). Types: 0 directional, 1 point,
// 2 spot, 3 rect, 4 disc. Rect and disc lights face direction_type.xyz,
// reach as far as their power lights a surface with 0.1 lux, and carry
// luminance (nits) in color_intensity.w.
struct GpuLight3D {
    position_range:  vec4<f32>,   // xyz = position, w = range (0 for directional)
    direction_type:  vec4<f32>,   // xyz = direction (area: normal), w = type
    color_intensity: vec4<f32>,   // xyz = color (linear), w = intensity
    spot_angles:     vec4<f32>,   // x = cos(inner), y = cos(outer), z = first shadow slot, w = slot count
    // w = source size: angular radius (radians) for directional, radius
    // for point and spot, half height for rect, radius for disc. xyz =
    // the area light's local +X axis scaled by its half width or radius.
    shape:           vec4<f32>,
    // x = LIGHT_FLAG_* bits, y = contact shadow mask bit, z = atmosphere
    // role (0 none, 1 primary, 2 secondary), w = reserved (0); y is
    // LIGHT_PARAM_NONE when unset.
    params:          vec4<u32>,
    // x = layer_mask (RenderLayerMask bits), y = cookie index, z = IES
    // profile index, w = volumetric intensity (f32 bits); y and z are
    // LIGHT_PARAM_NONE when unset.
    extra:           vec4<u32>,
};

fn light_affects_layers(light: GpuLight3D, receiver_layers: u32) -> bool {
    return (light.extra.x & receiver_layers) != 0u;
}

struct LightBuffer3D {
    count: u32,
    _pad0: u32,
    _pad1: u32,
    _pad2: u32,
    lights: array<GpuLight3D, 256>,
};

// 64-byte cookie or IES profile projection record stored in `LightCookieTable`.
// - Directional cookie: row0 = (right/size.x, -dot(origin, right/size.x)+0.5),
//   row1 = (-up/size.y, dot(origin, up/size.y)+0.5), row2 = 0.
// - Spot cookie: row0 = (right*s, -dot(origin, right*s)),
//   row1 = (-up*s, dot(origin, up*s)), row2 = (forward, -dot(origin, forward))
//   with s = 0.5 / tan(outer_angle).
// - Point cookie: row0.xyz = right, row1.xyz = up, row2.xyz = forward.
// - Rect cookie: same planar mapping as directional, clamped to [0, 1]^2.
// - IES profile (Point/Spot): row0 = (right, theta_min_rad),
//   row1 = (up, theta_max_rad), row2 = (forward, 0.0).
// - uv_rect: [u_min, v_min, u_size, v_size] in `light_cookie_atlas`.
struct GpuLightCookie {
    row0: vec4<f32>,
    row1: vec4<f32>,
    row2: vec4<f32>,
    uv_rect: vec4<f32>,
};

struct LightCookieTable {
    slots: array<GpuLightCookie, 256>,
};
