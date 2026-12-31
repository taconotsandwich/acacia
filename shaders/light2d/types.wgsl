const LIGHT_2D_TYPE_AMBIENT: f32 = 0.0;
const LIGHT_2D_TYPE_DIRECTIONAL: f32 = 1.0;
const LIGHT_2D_TYPE_POINT: f32 = 2.0;
const LIGHT_2D_TYPE_SPOT: f32 = 3.0;

struct GpuLight2D {
    position_range:  vec4<f32>,
    direction_type:  vec4<f32>,
    color_intensity: vec4<f32>,
    spot_angles:     vec4<f32>,
    shadow_cone:     vec4<f32>,
    target_layers_lo: vec4<u32>,
    target_layers_hi: vec4<u32>,
    // xy: the light's +X over the side of its radius square. Zero with
    // `cookie_uv_rect` while the light draws no cookie.
    cookie_axis:     vec4<f32>,
    // [u_min, v_min, u_size, v_size] of the cookie in the 2D cookie atlas.
    cookie_uv_rect:  vec4<f32>,
};

struct LightBuffer2D {
    count: u32,
    _pad0: u32,
    _pad1: u32,
    _pad2: u32,
    // As many lights as the frame streams, at least one: `count` of them are
    // live, up to 256.
    lights: array<GpuLight2D>,
};
