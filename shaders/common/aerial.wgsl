// Finite atmosphere transport sampled at the surface's view depth.
struct AerialTransport {
    luminance: vec3<f32>,
    transmittance: vec3<f32>,
};

fn sample_aerial(luminance: texture_3d<f32>, transmission: texture_3d<f32>,
    volume_sampler: sampler, uv: vec2<f32>, view_depth: f32, far: f32) -> AerialTransport {
    let slices = f32(textureDimensions(luminance).z);
    let fraction = clamp(view_depth / far, 0.0, 1.0);
    let z = (sqrt(fraction) * (slices - 1.0) + 0.5) / slices;
    var light = textureSampleLevel(luminance, volume_sampler, vec3<f32>(uv, z), 0.0).rgb;
    var trans = textureSampleLevel(transmission, volume_sampler, vec3<f32>(uv, z), 0.0).rgb;
    if slices == 1.0 {
        light *= fraction;
        trans = mix(vec3<f32>(1.0), trans, fraction);
    }
    return AerialTransport(light, trans);
}

// Integrated near-field fog is in front of the atmospheric segment.
fn compose_fog_aerial(aerial: AerialTransport, fog: vec4<f32>) -> AerialTransport {
    return AerialTransport(fog.rgb + fog.a * aerial.luminance, fog.a * aerial.transmittance);
}
