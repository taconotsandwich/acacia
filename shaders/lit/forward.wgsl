// lit/forward.wgsl - Blinn-Phong forward lit material shader
#import "../common/math.wgsl"
#import "../common/uniforms.wgsl"
#import "../common/vertex.wgsl"
#import "../light/types.wgsl"

#ifdef LOD_CROSSFADE
#import "../common/lod_dither.wgsl"
#endif

struct LitMaterialUniforms {
    base_color:   vec4<f32>,
    shininess:    f32,
    alpha_cutoff: f32,
    has_texture:  u32,
    _padding:     f32,
    tiling:       vec2<f32>,
    offset:       vec2<f32>,
};

@group(3) @binding(0) var<uniform> material: LitMaterialUniforms;
@group(3) @binding(1) var albedo_texture: texture_2d<f32>;
@group(3) @binding(2) var albedo_sampler: sampler;

#ifdef FORWARD_PLUS
struct ForwardPlusParams {
    tile_size: u32,
    tile_count_x: u32,
    tile_count_y: u32,
    cluster_count_z: u32,
    max_lights_per_cluster: u32,
    light_count: u32,
    viewport_width: u32,
    viewport_height: u32,
    near_plane: f32,
    far_plane: f32,
    _pad0: u32,
    _pad1: u32,
};

struct ForwardPlusCluster {
    offset: u32,
    count: u32,
    _pad0: u32,
    _pad1: u32,
};

@group(4) @binding(0)
var<storage, read> forward_plus_params: ForwardPlusParams;
@group(4) @binding(1)
var<storage, read> forward_plus_clusters: array<ForwardPlusCluster>;
@group(4) @binding(2)
var<storage, read> forward_plus_light_indices: array<u32>;

fn forward_plus_cluster_index(in: VertexOutput) -> u32 {
    let tile_x = min(
        u32(in.clip_position.x) / forward_plus_params.tile_size,
        forward_plus_params.tile_count_x - 1u,
    );
    let tile_y = min(
        u32(in.clip_position.y) / forward_plus_params.tile_size,
        forward_plus_params.tile_count_y - 1u,
    );

    let view_pos = camera.view * vec4<f32>(in.world_position, 1.0);
    let near_plane = max(forward_plus_params.near_plane, 0.0001);
    let far_plane = max(forward_plus_params.far_plane, near_plane + 0.0001);
    let depth = clamp(-view_pos.z, near_plane, far_plane);
    let z_norm = clamp((depth - near_plane) / (far_plane - near_plane), 0.0, 0.99999);
    let z_slice = min(
        u32(z_norm * f32(forward_plus_params.cluster_count_z)),
        forward_plus_params.cluster_count_z - 1u,
    );

    return (z_slice * forward_plus_params.tile_count_y + tile_y)
        * forward_plus_params.tile_count_x
        + tile_x;
}
#endif

#ifdef BINDLESS
// Bindless GPU-driven lit path (slice 5). The albedo array + sampler + per-slot
// params live on a DEDICATED group (6) so groups 0-5 keep the exact bindings the
// non-bindless lit pipeline uses (group 5 is reserved for FORWARD_PLUS there).
// Each GPU-driven instance indexes this array by its own `material_index`, so a
// single draw of N instances samples N distinct albedos with no per-draw rebind.
// Non-uniform indexing is required because the index varies per fragment across
// the draw. This path is NON-Forward+ only (BINDLESS and FORWARD_PLUS are never
// combined this slice), so the fragment below loops the full light buffer.
@group(5) @binding(0) var bindless_textures: binding_array<texture_2d<f32>>;
@group(5) @binding(1) var bindless_sampler: sampler;

// Per-material parameters, one entry per bindless slot (same index as the
// texture: `material_index`). Replaces the per-batch group-3 `material` uniform
// on the bindless path so a single GPU-driven lit draw can mix instances with
// DIFFERENT base colours / tiling / offset / alpha cutoff / shininess -- each
// instance reads its own record here. Matches the shared `MaterialParams`
// `#[repr(C)]` struct on the Rust side (and the unlit shader's copy).
struct MaterialParams {
    base_color:   vec4<f32>,
    tiling:       vec2<f32>,
    offset:       vec2<f32>,
    alpha_cutoff: f32,
    has_texture:  u32,
    shininess:    f32,
    _pad:         f32,
};
@group(5) @binding(2) var<storage, read> material_params: array<MaterialParams>;
#endif

// The Blinn-Phong helpers take `shininess` as an explicit parameter rather than
// reading the group-3 `material` uniform directly, so the SAME math serves both
// the legacy fragment (which passes `material.shininess`) and the BINDLESS
// fragment (which passes the per-instance `MaterialParams.shininess`). This
// keeps the specular response byte-identical between the two paths.
fn blinn_phong_directional(
    light: GpuLight3D,
    normal: vec3<f32>,
    view_dir: vec3<f32>,
    shininess: f32,
) -> vec3<f32> {
    let light_dir = normalize(-light.direction_type.xyz);
    let color = light.color_intensity.xyz * light.color_intensity.w;

    // Diffuse
    let n_dot_l = max(dot(normal, light_dir), 0.0);
    let diffuse = color * n_dot_l;

    // Specular (Blinn-Phong half-vector)
    let half_dir = normalize(light_dir + view_dir);
    let n_dot_h = max(dot(normal, half_dir), 0.0);
    let specular = color * pow(n_dot_h, shininess);

    return diffuse + specular;
}

fn attenuation(distance: f32, range: f32) -> f32 {
    let ratio = distance / range;
    let ratio2 = ratio * ratio;
    let ratio4 = ratio2 * ratio2;
    let falloff = saturate(1.0 - ratio4);
    return (falloff * falloff) / max(distance * distance, EPSILON);
}

fn blinn_phong_point(
    light: GpuLight3D,
    normal: vec3<f32>,
    view_dir: vec3<f32>,
    world_pos: vec3<f32>,
    shininess: f32,
) -> vec3<f32> {
    let to_light = light.position_range.xyz - world_pos;
    let distance = length(to_light);
    let range = light.position_range.w;
    if (distance > range) {
        return vec3<f32>(0.0);
    }

    let light_dir = normalize(to_light);
    let color = light.color_intensity.xyz * light.color_intensity.w;
    let atten = attenuation(distance, range);

    // Diffuse
    let n_dot_l = max(dot(normal, light_dir), 0.0);
    let diffuse = color * n_dot_l * atten;

    // Specular (Blinn-Phong half-vector)
    let half_dir = normalize(light_dir + view_dir);
    let n_dot_h = max(dot(normal, half_dir), 0.0);
    let specular = color * pow(n_dot_h, shininess) * atten;

    return diffuse + specular;
}

fn blinn_phong_spot(
    light: GpuLight3D,
    normal: vec3<f32>,
    view_dir: vec3<f32>,
    world_pos: vec3<f32>,
    shininess: f32,
) -> vec3<f32> {
    let to_light = light.position_range.xyz - world_pos;
    let distance = length(to_light);
    let range = light.position_range.w;
    if (distance > range) {
        return vec3<f32>(0.0);
    }

    let light_dir = normalize(to_light);
    let spot_dir = normalize(light.direction_type.xyz);
    let cos_angle = dot(-light_dir, spot_dir);

    let cos_inner = light.spot_angles.x;
    let cos_outer = light.spot_angles.y;
    if (cos_angle < cos_outer) {
        return vec3<f32>(0.0);
    }

    let spot_factor = clamp(
        (cos_angle - cos_outer) / (cos_inner - cos_outer),
        0.0,
        1.0,
    );

    let color = light.color_intensity.xyz * light.color_intensity.w;
    let atten = attenuation(distance, range) * spot_factor;

    // Diffuse
    let n_dot_l = max(dot(normal, light_dir), 0.0);
    let diffuse = color * n_dot_l * atten;

    // Specular (Blinn-Phong half-vector)
    let half_dir = normalize(light_dir + view_dir);
    let n_dot_h = max(dot(normal, half_dir), 0.0);
    let specular = color * pow(n_dot_h, shininess) * atten;

    return diffuse + specular;
}

#ifdef BINDLESS
@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    // Per-instance material from this draw's bindless slot. Mirrors the legacy
    // (non-Forward+) fragment's math EXACTLY, sourcing base_color / tiling /
    // offset / alpha_cutoff / has_texture / shininess from the per-material
    // params (+ bindless albedo) instead of the group-3 uniform, so the
    // GPU-driven lit output is byte-identical to the legacy per-entity draw. The
    // group-3 `material` uniform is NOT read on this path, and FORWARD_PLUS is
    // never combined with BINDLESS this slice (the producer keeps Forward+ frames
    // fully legacy), so this loops the full light buffer like the #else branch.
    let p = material_params[in.material_index];

    var base = p.base_color;
    if (p.has_texture != 0u) {
        let uv = in.uv * p.tiling + p.offset;
        base = base * textureSample(bindless_textures[in.material_index], bindless_sampler, uv);
    }
    base = base * in.color;

    if (p.alpha_cutoff > 0.0) {
        if (base.a < p.alpha_cutoff) {
            discard;
        }
    }

    let normal = normalize(in.world_normal);
    let view_dir = normalize(camera.camera_position - in.world_position);

    // Ambient term
    let ambient = vec3<f32>(0.03) * base.rgb;
    var color = ambient;

    let count = light_buffer.count;
    for (var i = 0u; i < count; i = i + 1u) {
        let light = light_buffer.lights[i];
        let light_type = light.direction_type.w;

        if (light_type < 0.5) {
            // Directional
            color = color + base.rgb * blinn_phong_directional(light, normal, view_dir, p.shininess);
        } else if (light_type < 1.5) {
            // Point
            color = color + base.rgb * blinn_phong_point(light, normal, view_dir, in.world_position, p.shininess);
        } else {
            // Spot
            color = color + base.rgb * blinn_phong_spot(light, normal, view_dir, in.world_position, p.shininess);
        }
    }

    return vec4<f32>(color, base.a);
}
#else
@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    // Crossfade factor is delivered via the instance storage buffer
    // (commit 2.3). The baseline variant ignores it; the LOD_CROSSFADE
    // variant feeds it through the screen-space dither discard below so
    // the per-pipeline split actually changes fragment behavior.
    let crossfade_factor: f32 = in.crossfade_factor;
#ifdef LOD_CROSSFADE
    if (lod_dither_discard(in.clip_position.xy, crossfade_factor)) {
        discard;
    }
#endif

    var base = material.base_color;
    if (material.has_texture != 0u) {
        let uv = in.uv * material.tiling + material.offset;
        base = base * textureSample(albedo_texture, albedo_sampler, uv);
    }
    base = base * in.color;

    if (material.alpha_cutoff > 0.0) {
        if (base.a < material.alpha_cutoff) {
            discard;
        }
    }

    let normal = normalize(in.world_normal);
    let view_dir = normalize(camera.camera_position - in.world_position);

    // Ambient term
    let ambient = vec3<f32>(0.03) * base.rgb;
    var color = ambient;

#ifdef FORWARD_PLUS
    let count = light_buffer.count;
    for (var i = 0u; i < count; i = i + 1u) {
        let light = light_buffer.lights[i];
        if (light.direction_type.w < 0.5) {
            color = color + base.rgb * blinn_phong_directional(light, normal, view_dir, material.shininess);
        }
    }

    let cluster = forward_plus_clusters[forward_plus_cluster_index(in)];
    for (var i = 0u; i < cluster.count; i = i + 1u) {
        let light_index = forward_plus_light_indices[cluster.offset + i];
        let light = light_buffer.lights[light_index];
        let light_type = light.direction_type.w;

        if (light_type >= 0.5 && light_type < 1.5) {
            color = color + base.rgb * blinn_phong_point(light, normal, view_dir, in.world_position, material.shininess);
        } else if (light_type >= 1.5) {
            color = color + base.rgb * blinn_phong_spot(light, normal, view_dir, in.world_position, material.shininess);
        }
    }
#else
    let count = light_buffer.count;
    for (var i = 0u; i < count; i = i + 1u) {
        let light = light_buffer.lights[i];
        let light_type = light.direction_type.w;

        if (light_type < 0.5) {
            // Directional
            color = color + base.rgb * blinn_phong_directional(light, normal, view_dir, material.shininess);
        } else if (light_type < 1.5) {
            // Point
            color = color + base.rgb * blinn_phong_point(light, normal, view_dir, in.world_position, material.shininess);
        } else {
            // Spot
            color = color + base.rgb * blinn_phong_spot(light, normal, view_dir, in.world_position, material.shininess);
        }
    }
#endif

    return vec4<f32>(color, base.a);
}
#endif
