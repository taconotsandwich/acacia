struct ProbeVolume {
    world_to_local: array<vec4<f32>, 3>,
    half_size_blend: vec4<f32>,
    counts_offset: vec4<u32>,
    strides_priority: vec4<u32>,
};

struct ProbeVolumeAtlas {
    count: u32,
    payload_texels: u32,
    lightmap_count: u32,
    lightmap_offset: u32,
    volumes: array<ProbeVolume, 8>,
    payload: array<vec2<u32>>,
};

@group(1) @binding(25) var<storage, read> probe_volumes: ProbeVolumeAtlas;
#import "lightmaps.wgsl"

fn probe_volume_texel(volume: ProbeVolume, block: u32, probe: vec3<u32>) -> vec4<f32> {
    let index = volume.counts_offset.w + block * volume.strides_priority.z
        + probe.z * volume.strides_priority.y + probe.y * volume.strides_priority.x + probe.x;
    if index >= probe_volumes.payload_texels { return vec4<f32>(0.0); }
    let words = probe_volumes.payload[index];
    return vec4<f32>(unpack2x16float(words.x), unpack2x16float(words.y));
}

struct VolumeSample {
    irradiance: vec3<f32>,
    sky_visibility: f32,
    coverage: f32,
};

fn sample_probe_volume(volume: ProbeVolume, world_position: vec3<f32>, normal: vec3<f32>) -> VolumeSample {
    let point = vec4<f32>(world_position, 1.0);
    let local = vec3<f32>(dot(volume.world_to_local[0], point), dot(volume.world_to_local[1], point), dot(volume.world_to_local[2], point));
    let half_size = volume.half_size_blend.xyz;
    let inside = half_size - abs(local);
    if any(inside < vec3<f32>(0.0)) { return VolumeSample(vec3<f32>(0.0), 0.0, 0.0); }
    let counts = volume.counts_offset.xyz;
    let grid = clamp((local / (2.0 * half_size) + 0.5) * vec3<f32>(counts - vec3<u32>(1u)), vec3<f32>(0.0), vec3<f32>(counts - vec3<u32>(1u)));
    let base = min(vec3<u32>(floor(grid)), counts - vec3<u32>(2u));
    let fraction = grid - vec3<f32>(base);
    var irradiance = vec3<f32>(0.0);
    var visibility = vec4<f32>(0.0);
    var valid_weight = 0.0;
    for (var corner = 0u; corner < 8u; corner++) {
        let offset = vec3<u32>(corner & 1u, (corner >> 1u) & 1u, (corner >> 2u) & 1u);
        let axis_weight = mix(vec3<f32>(1.0) - fraction, fraction, vec3<f32>(offset));
        let weight = axis_weight.x * axis_weight.y * axis_weight.z;
        let probe = base + offset;
        let l0 = probe_volume_texel(volume, 0u, probe);
        let accepted = weight * clamp(l0.w, 0.0, 1.0);
        irradiance += accepted * (l0.rgb
            + probe_volume_texel(volume, 1u, probe).rgb * normal.x
            + probe_volume_texel(volume, 2u, probe).rgb * normal.y
            + probe_volume_texel(volume, 3u, probe).rgb * normal.z);
        visibility += accepted * probe_volume_texel(volume, 4u, probe);
        valid_weight += accepted;
    }
    if valid_weight <= 0.0 { return VolumeSample(vec3<f32>(0.0), 0.0, 0.0); }
    let static_light = max(irradiance / valid_weight, vec3<f32>(0.0));
    let sky_visibility = clamp(dot(visibility / valid_weight, vec4<f32>(1.0, normal)), 0.0, 1.0);
    var boundary = 1.0;
    if volume.half_size_blend.w > 0.0 {
        boundary = clamp(min(inside.x, min(inside.y, inside.z)) / volume.half_size_blend.w, 0.0, 1.0);
    }
    return VolumeSample(static_light, sky_visibility, boundary * clamp(valid_weight, 0.0, 1.0));
}

fn volume_diffuse(world_position: vec3<f32>, normal: vec3<f32>) -> VolumeSample {
    var irradiance = vec3<f32>(0.0);
    var visibility = 0.0;
    var remaining = 1.0;
    var index = 0u;
    let count = min(probe_volumes.count, 8u);
    loop {
        if index >= count || remaining <= 0.0 { break; }
        let priority = probe_volumes.volumes[index].strides_priority.w;
        var weighted = vec3<f32>(0.0);
        var weighted_visibility = 0.0;
        var coverage = 0.0;
        loop {
            if index >= count { break; }
            let volume = probe_volumes.volumes[index];
            if volume.strides_priority.w != priority { break; }
            let sample = sample_probe_volume(volume, world_position, normal);
            weighted += sample.coverage * sample.irradiance;
            weighted_visibility += sample.coverage * sample.sky_visibility;
            coverage += sample.coverage;
            index++;
        }
        if coverage > 0.0 {
            let opacity = min(coverage, 1.0);
            irradiance += remaining * opacity * weighted / coverage;
            visibility += remaining * opacity * weighted_visibility / coverage;
            remaining *= 1.0 - opacity;
        }
    }
    return VolumeSample(irradiance, visibility + remaining, 1.0 - remaining);
}

fn baked_diffuse_irradiance(world_position: vec3<f32>, normal: vec3<f32>, sky: vec3<f32>, gi_index: u32, lightmap_uv: vec2<f32>) -> vec3<f32> {
    let volume = volume_diffuse(world_position, normal);
    let lightmap = sample_baked_lightmap(gi_index, lightmap_uv, normal);
    // Both bakes exclude the current environment. Select static diffuse once,
    // then apply the volume's directional visibility to the current sky once.
    return select(volume.irradiance, lightmap.irradiance, lightmap.valid)
        + sky * volume.sky_visibility;
}
