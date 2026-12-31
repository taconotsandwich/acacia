// lit/forward.wgsl - Blinn-Phong forward lit material shader
#ifdef BINDLESS
enable wgpu_binding_array;
#endif
#import "../common/math.wgsl"
#import "../common/material.wgsl"
#import "../common/uniforms.wgsl"
#import "../common/vertex.wgsl"
#import "../light/types.wgsl"
#import "../light/clusters.wgsl"
#import "../pbr/shading/sky.wgsl"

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

#ifdef BINDLESS
// Bindless materials use group 3 in place of the per-draw material bindings.
// Each instance selects its texture and parameters through material_index.
@group(3) @binding(0) var bindless_textures: binding_array<texture_2d<f32>>;
@group(3) @binding(1) var bindless_sampler: sampler;

// Per-material parameters, one entry per bindless slot (same index as the
// texture: `material_index`). Replaces the per-batch group-3 `material` uniform
// on the bindless path so a single GPU-driven lit draw can mix instances with
// DIFFERENT base colours / tiling / offset / alpha cutoff / shininess -- each
// instance reads its own record here. Matches the shared `MaterialParams`
// `#[repr(C)]` struct on the Rust side (and the unlit shader's copy).
@group(3) @binding(2) var<storage, read> material_params: array<MaterialParams>;
#else
@group(3) @binding(0) var<uniform> material: LitMaterialUniforms;
@group(3) @binding(1) var albedo_texture: texture_2d<f32>;
@group(3) @binding(2) var albedo_sampler: sampler;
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
    let color = light.color_intensity.xyz * light.color_intensity.w
            * atmosphere_light_transmittance(light.direction_type.w, light.params.z);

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
    return light_attenuation(distance, range);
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
    let color = light.color_intensity.xyz * light.color_intensity.w
            * atmosphere_light_transmittance(light.direction_type.w, light.params.z);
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

    let color = light.color_intensity.xyz * light.color_intensity.w
            * atmosphere_light_transmittance(light.direction_type.w, light.params.z);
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

// `color` plus the Blinn-Phong light the lights reaching the pixel at
// `frag_xy` reflect off `base` at `world_pos`. Rect and disc lights are not
// shaded yet.
fn blinn_phong_lights(
    color: vec3<f32>,
    base: vec3<f32>,
    normal: vec3<f32>,
    view_dir: vec3<f32>,
    world_pos: vec3<f32>,
    frag_xy: vec2<f32>,
    shininess: f32,
    receiver_layers: u32,
) -> vec3<f32> {
    let view_depth = -(camera.view * vec4<f32>(world_pos, 1.0)).z;
    let list = light_list(frag_xy, view_depth);
    var lit = color;
    for (var i = 0u; i < list.count; i = i + 1u) {
        let light = light_buffer.lights[light_list_light(list, i)];
        if (!light_affects_layers(light, receiver_layers)) {
            continue;
        }
        let light_type = light.direction_type.w;

        if (light_type < 0.5) {
            lit = lit + base * blinn_phong_directional(light, normal, view_dir, shininess);
        } else if (light_type < 1.5) {
            lit = lit + base * blinn_phong_point(light, normal, view_dir, world_pos, shininess);
        } else if (light_type < 2.5) {
            lit = lit + base * blinn_phong_spot(light, normal, view_dir, world_pos, shininess);
        }
    }
    return lit;
}

#ifdef BINDLESS
@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    // Per-instance material from this draw's bindless slot. Mirrors the legacy
    // fragment's math EXACTLY, sourcing base_color / tiling / offset /
    // alpha_cutoff / has_texture / shininess from the per-material params (+
    // bindless albedo) instead of the group-3 uniform, so the GPU-driven lit
    // output is byte-identical to the legacy per-entity draw. The group-3
    // `material` uniform is NOT read on this path.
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
    let ambient = sky_diffuse_irradiance(normal) * base.rgb;
    let color = blinn_phong_lights(
        ambient,
        base.rgb,
        normal,
        view_dir,
        in.world_position,
        in.clip_position.xy,
        p.shininess,
        in.layer_mask,
    );

    // Lit light takes the camera's exposure.
    return apply_vertex_media(in, vec4<f32>(color * camera.pre_exposure, base.a));
}
#else
fn resolve_lit_material(override_slot: u32) -> LitMaterialUniforms {
    if (override_slot == 0u) {
        return material;
    }
    let v0 = object_material_uniforms[override_slot + 0u];
    let v1 = object_material_uniforms[override_slot + 1u];
    let v2 = object_material_uniforms[override_slot + 2u];
    return LitMaterialUniforms(
        bitcast<vec4<f32>>(v0),
        bitcast<f32>(v1.x),
        bitcast<f32>(v1.y),
        material.has_texture,
        0.0,
        bitcast<vec2<f32>>(v2.xy),
        bitcast<vec2<f32>>(v2.zw),
    );
}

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

    let mat = resolve_lit_material(in.override_slot);
    var base = mat.base_color;
    // The texture flag comes from the shared material, never through `mat`: a
    // branch around an implicit-derivative sample must be uniform, and `mat`
    // varies with the instance's override slot.
    if (material.has_texture != 0u) {
        let uv = in.uv * mat.tiling + mat.offset;
        base = base * textureSample(albedo_texture, albedo_sampler, uv);
    }
    base = base * in.color;

    if (mat.alpha_cutoff > 0.0) {
        if (base.a < mat.alpha_cutoff) {
            discard;
        }
    }

    let normal = normalize(in.world_normal);
    let view_dir = normalize(camera.camera_position - in.world_position);

    // Ambient term
    let ambient = sky_diffuse_irradiance(normal) * base.rgb;
    let color = blinn_phong_lights(
        ambient,
        base.rgb,
        normal,
        view_dir,
        in.world_position,
        in.clip_position.xy,
        mat.shininess,
        in.layer_mask,
    );

    // Lit light takes the camera's exposure.
    return apply_vertex_media(in, vec4<f32>(color * camera.pre_exposure, base.a));
}
#endif
