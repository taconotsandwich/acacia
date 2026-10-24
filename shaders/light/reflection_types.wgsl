struct ReflectionProbe {
    world_to_probe_x: vec4<f32>,
    world_to_probe_y: vec4<f32>,
    world_to_probe_z: vec4<f32>,
    center_radius: vec4<f32>,
    half_size_blend: vec4<f32>,
    world_center_radius: vec4<f32>,
    metadata: vec4<i32>,
};

struct ReflectionProbeTable {
    count: u32,
    _pad0: u32,
    _pad1: u32,
    _pad2: u32,
    probes: array<ReflectionProbe, 32>,
};
