// One profile ABI for spatial diffusion and thin per-light transmission.
struct DiffusionProfile {
    scatter: vec4<f32>,
    transmission: vec4<f32>,
    thickness: vec4<f32>,
};

fn no_diffusion_profile() -> DiffusionProfile {
    return DiffusionProfile(vec4<f32>(0.0), vec4<f32>(0.0), vec4<f32>(0.0));
}

fn thin_burley_tail(distance: f32, thickness: f32) -> f32 {
    if thickness == 0.0 { return 1.0; }
    if distance <= 0.0 { return 0.0; }
    return 0.25 * exp(-thickness / distance) + 0.75 * exp(-thickness / (3.0 * distance));
}

// External-angle dielectric interface transmission, reciprocal at entry/exit.
fn thin_interface(cosine: f32, ior: f32) -> f32 {
    if ior <= 1.0 { return 1.0; }
    let c = clamp(cosine, 0.0, 1.0);
    if c == 0.0 { return 0.0; }
    let refracted = sqrt(max(1.0 - (1.0 - c * c) / (ior * ior), 0.0));
    let s = (c - ior * refracted) / (c + ior * refracted);
    let p = (ior * c - refracted) / (ior * c + refracted);
    return 1.0 - 0.5 * (s * s + p * p);
}

// Normal slab thickness in metres; entry is the punctual or finite-emitter
// interface throughput. No destination albedo, mask or exposure.
fn thin_transmittance(profile: DiffusionProfile, normalized: f32, entry_transmission: f32, exit: f32) -> vec3<f32> {
    let thickness = mix(profile.thickness.x, profile.thickness.y, clamp(normalized, 0.0, 1.0));
    let boundaries = entry_transmission * thin_interface(exit, profile.transmission.w);
    let tail = vec3<f32>(thin_burley_tail(profile.scatter.r, thickness),
        thin_burley_tail(profile.scatter.g, thickness), thin_burley_tail(profile.scatter.b, thickness));
    return profile.transmission.rgb * tail * boundaries;
}
