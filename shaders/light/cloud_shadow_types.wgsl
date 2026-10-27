struct CloudShadowParameters {
    world_min: vec4<f32>,
    world_scale: vec4<f32>,
    tile: vec4<u32>,
    state: vec4<u32>, // enabled, cookie slot, physical side, reserved
};
