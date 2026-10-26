// One profile ABI for spatial diffusion and thin per-light transmission.
struct DiffusionProfile {
    scatter: vec4<f32>,
    transmission: vec4<f32>,
    thickness: vec4<f32>,
};
