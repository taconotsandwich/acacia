#import "../../light/reflection_types.wgsl"
#import "../../light/clusters.wgsl"

@group(1) @binding(11) var ibl_prefilter: texture_cube_array<f32>;
@group(1) @binding(12) var ibl_prefilter_sampler: sampler;
@group(1) @binding(16) var<uniform> reflection_probes: ReflectionProbeTable;

fn probe_local_position(probe: ReflectionProbe, world_position: vec3<f32>) -> vec3<f32> {
    let position = vec4<f32>(world_position, 1.0);
    return vec3<f32>(dot(probe.world_to_probe_x, position), dot(probe.world_to_probe_y, position), dot(probe.world_to_probe_z, position));
}

fn probe_weight(probe: ReflectionProbe, local_position: vec3<f32>) -> f32 {
    let point = local_position - probe.center_radius.xyz;
    var distance = probe.center_radius.w - length(point);
    if probe.metadata.y == 0 {
        let distances = probe.half_size_blend.xyz - abs(point);
        distance = min(distances.x, min(distances.y, distances.z));
    }
    if distance <= 0.0 { return 0.0; }
    if probe.half_size_blend.w <= 0.0 { return 1.0; }
    return clamp(distance / probe.half_size_blend.w, 0.0, 1.0);
}

fn probe_direction(probe: ReflectionProbe, local_position: vec3<f32>, direction: vec3<f32>) -> vec3<f32> {
    if probe.metadata.z == 0 || probe.metadata.y != 0 { return direction; }
    let inverse_rotation = transpose(mat3x3<f32>(probe.world_to_probe_x.xyz, probe.world_to_probe_y.xyz, probe.world_to_probe_z.xyz));
    let local_direction = inverse_rotation * direction;
    let side = select(-probe.half_size_blend.xyz, probe.half_size_blend.xyz, local_direction >= vec3<f32>(0.0));
    let safe_direction = select(-vec3<f32>(1.0), vec3<f32>(1.0), local_direction >= vec3<f32>(0.0)) * max(abs(local_direction), vec3<f32>(0.00001));
    let distances = (probe.center_radius.xyz + side - local_position) / safe_direction;
    let distance = max(0.0, min(distances.x, min(distances.y, distances.z)));
    return transpose(inverse_rotation) * (local_position + local_direction * distance);
}

fn reflection_radiance(world_position: vec3<f32>, direction: vec3<f32>, lod: f32, frag_xy: vec2<f32>) -> vec3<f32> {
    var list = LightList(0u, reflection_probes.count, false);
    if light_cluster_params.cluster_count_z != 0u {
        let depth = -(camera.view * vec4<f32>(world_position, 1.0)).z;
        let cluster = read_light_cluster(light_cluster_index(frag_xy, depth));
        list = LightList(cluster.probe_offset, cluster.probe_count, true);
    }
    var result = vec3<f32>(0.0);
    var remaining = 1.0;
    var weighted = vec3<f32>(0.0);
    var total_weight = 0.0;
    var importance = 0;
    for (var item = 0u; item < list.count; item++) {
        let index = light_list_light(list, item);
        let probe = reflection_probes.probes[index];
        if item > 0u && probe.metadata.w != importance {
            if total_weight > 0.0 {
                let contribution = remaining * min(total_weight, 1.0);
                result += weighted * (contribution / total_weight);
                remaining -= contribution;
            }
            weighted = vec3<f32>(0.0);
            total_weight = 0.0;
        }
        importance = probe.metadata.w;
        let local_position = probe_local_position(probe, world_position);
        let weight = probe_weight(probe, local_position);
        if weight > 0.0 && remaining > 0.0 {
            let corrected_direction = probe_direction(probe, local_position, direction);
            weighted += textureSampleLevel(ibl_prefilter, ibl_prefilter_sampler, corrected_direction, probe.metadata.x, lod).rgb * weight;
            total_weight += weight;
        }
    }
    if total_weight > 0.0 {
        let contribution = remaining * min(total_weight, 1.0);
        result += weighted * (contribution / total_weight);
        remaining -= contribution;
    }
    return result + textureSampleLevel(ibl_prefilter, ibl_prefilter_sampler, direction, 0, lod).rgb * remaining;
}
