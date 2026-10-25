// Current and retained cascades share periodic sampling and footprint weights.
fn texel(cascade: u32, coord: vec2<i32>, previous: bool) -> vec3<f32> {
#ifdef HAS_MOTION
    if previous {
        switch cascade {
            case 0u: { return textureLoad(previous_cascade0, coord, 0).xyz; }
            case 1u: { return textureLoad(previous_cascade1, coord, 0).xyz; }
            case 2u: { return textureLoad(previous_cascade2, coord, 0).xyz; }
            default: { return textureLoad(previous_cascade3, coord, 0).xyz; }
        }
    }
#endif
    switch cascade {
        case 0u: {
            return textureLoad(cascade0, coord, 0).xyz;
        }
        case 1u: {
            return textureLoad(cascade1, coord, 0).xyz;
        }
        case 2u: {
            return textureLoad(cascade2, coord, 0).xyz;
        }
        default: {
            return textureLoad(cascade3, coord, 0).xyz;
        }
    }
}

// The cascade's displacement at `local`, bilinear between the texels of its
// periodic patch. Resolutions are powers of two, so a mask wraps the patch.
fn cascade_sample(cascade: u32, local: vec2<f32>, previous: bool) -> vec3<f32> {
    let resolution = i32(surface.resolutions[cascade]);
    let cell = fract(local / surface.patch_sizes[cascade]) * f32(resolution);
    let base = floor(cell);
    let blend = cell - base;
    let wrap = vec2<i32>(resolution - 1);
    let low = vec2<i32>(base) & wrap;
    let high = (low + vec2<i32>(1)) & wrap;
    let near = mix(texel(cascade, low, previous), texel(cascade, vec2<i32>(high.x, low.y), previous), blend.x);
    let far = mix(texel(cascade, vec2<i32>(low.x, high.y), previous), texel(cascade, high, previous), blend.x);
    return mix(near, far, blend.y);
}

// How much of the cascade a sample `footprint` m wide carries: all of it
// while its shortest wave spans four footprints, none once it spans two.
fn cascade_weight(cascade: u32, footprint: f32) -> f32 {
    return saturate(surface.shortest_waves[cascade] / (2.0 * footprint) - 1.0);
}

fn displacement(local: vec2<f32>, footprint: f32, previous: bool) -> vec3<f32> {
    var sum = vec3<f32>(0.0);
    for (var cascade = 0u; cascade < CASCADES; cascade = cascade + 1u) {
        let weight = cascade_weight(cascade, footprint);
        if (weight > 0.0) {
            sum = sum + weight * cascade_sample(cascade, local, previous);
        }
    }
    return sum;
}
