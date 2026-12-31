// pbr/passes.wgsl - Shared geometry, depth-normal and forward PBR passes
#import "../common/uniforms.wgsl"
#import "../common/vertex.wgsl"
#import "../common/gbuffer_output.wgsl"
#import "brdf.wgsl"
#import "../light/types.wgsl"

#ifdef LOD_CROSSFADE
#import "../common/lod_dither.wgsl"
#endif

#import "gbuffer_encode.wgsl"
#import "shading/direct.wgsl"
#import "shading/indirect.wgsl"

// Surface provider contract: sample_pbr_surface(VertexOutput) -> PbrSurface;
// material_double_sided(), material_has_clearcoat(), material_has_sheen(),
// material_has_anisotropy() -> bool; material_alpha_cutoff(VertexOutput),
// material_ior(VertexOutput), material_attenuation_distance(VertexOutput) -> f32;
// material_attenuation_color(VertexOutput) -> vec3<f32>.

// The samples a surface covers: all of them, unless its material has an
// alpha cutoff. A single-sampled surface under the cutoff is discarded.
// Under ALPHA_TO_COVERAGE, a multisampled build, the alpha becomes coverage
// instead: sharpened by its screen-space change so its edge spans about a
// pixel, it covers sample i once it passes the radical inverse of i, which
// is ceil(n * a) of n samples for every power-of-two n.
fn alpha_coverage(surface: PbrSurface, in: VertexOutput) -> u32 {
    let alpha = surface.base_color.a;
    let cutoff = material_alpha_cutoff(in);
#ifdef ALPHA_TO_COVERAGE
    // Taken before the cutoff, which varies with the instance, can return:
    // derivatives need uniform control flow.
    let alpha_width = fwidth(alpha);
#endif
    if (cutoff <= 0.0) {
        return 0xffffffffu;
    }
#ifdef ALPHA_TO_COVERAGE
    let a = saturate((alpha - cutoff) / max(alpha_width, 1e-4) + 0.5);
    var mask = 0u;
    for (var i = 0u; i < 16u; i++) {
        if (a > ldexp(f32(reverseBits(i)), -32)) {
            mask |= 1u << i;
        }
    }
    if (mask == 0u) {
        discard;
    }
    return mask;
#else
    if (alpha < cutoff) {
        discard;
    }
    return 0xffffffffu;
#endif
}

@fragment
fn fs_main(in: VertexOutput, @builtin(front_facing) front_facing: bool) -> GBufferOutput {
    var out: GBufferOutput;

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

    var surface = sample_pbr_surface(in);
    // A double-sided material's back faces receive the geometric normal
    // reversed so lighting treats them as facing the viewer. Single-sided
    // materials leave the flag off, so this branch never runs for them.
    if (material_double_sided() && !front_facing) {
        surface.normal = -surface.normal;
        surface.geo_normal = -surface.geo_normal;
        surface.clearcoat_normal = -surface.clearcoat_normal;
    }
    let coverage = alpha_coverage(surface, in);
#ifdef ALPHA_TO_COVERAGE
    out.coverage = coverage;
#endif

    // Deferred surfaces have no specular lobe, so their F0 is grey; the
    // metadata channels carry the 1-based instance-table receiver slot in
    // bits 0..30 and GBUFFER_RECEIVER_NO_LIGHTMAP in bit 31 when this draw
    // has no lightmap UVs (e.g. a non-UV1 LOD crossfading with a UV1 level).
    let receiver_meta = (in.receiver_slot & GBUFFER_RECEIVER_SLOT_MASK)
        | select(0u, GBUFFER_RECEIVER_NO_LIGHTMAP, in.gi_index == 0u);
    out.albedo = gbuffer_pack_albedo(
        vec4<f32>(surface.base_color.rgb, encode_dielectric_f0(surface.specular_f0.r)),
        receiver_meta,
    );
    // A Hair surface keeps its strand where the normal goes.
    let hair = surface.model == SHADING_MODEL_HAIR;
    out.normal = gbuffer_pack_normal(select(surface.normal, surface.aniso_t, hair), surface.lightmap_uv);
    out.metallic_roughness = gbuffer_pack_mr(vec2<f32>(surface.metallic, surface.roughness), surface.occlusion);
    let slab = encode_gbuffer_slab(surface, gbuffer_extension());
    out.emissive = vec4<f32>(surface.emissive * camera.pre_exposure, slab.t);
    out.model = slab.model;
    return out;
}

// The one extension the material routed to the G-buffer may carry.
fn gbuffer_extension() -> u32 {
    if material_has_clearcoat() {
        return GBUFFER_EXTENSION_COAT;
    }
    if material_has_sheen() {
        return GBUFFER_EXTENSION_SHEEN;
    }
    if material_has_anisotropy() {
        return GBUFFER_EXTENSION_ANISOTROPY;
    }
    return GBUFFER_EXTENSION_NONE;
}

// The normal and metallic-roughness of the depth-normal prepass, laid out
// as the G-buffer lays them out, for the screen-space effects of the
// forward paths.
struct DepthNormalOutput {
    @location(0) normal: vec4<u32>,
    @location(1) metallic_roughness: vec2<u32>,
#ifdef ALPHA_TO_COVERAGE
    @builtin(sample_mask) coverage: u32,
#endif
};

// A forward pass's color, with the samples it covers in a multisampled
// build, the ones the depth-normal prepass covered.
struct ForwardOutput {
    @location(0) color: vec4<f32>,
#ifdef ALPHA_TO_COVERAGE
    @builtin(sample_mask) coverage: u32,
#endif
};

fn forward_output(color: vec4<f32>, coverage: u32) -> ForwardOutput {
    var out: ForwardOutput;
    // Both reflected and transmitted light have taken pre-exposure here.
    // Saturate only at the half-float target boundary, after they combine.
    out.color = vec4<f32>(min(color.rgb, vec3<f32>(HALF_MAX)), color.a);
#ifdef ALPHA_TO_COVERAGE
    out.coverage = coverage;
#endif
    return out;
}

@fragment
fn fs_depth_normal(in: VertexOutput, @builtin(front_facing) front_facing: bool) -> DepthNormalOutput {
    let crossfade_factor: f32 = in.crossfade_factor;
#ifdef LOD_CROSSFADE
    if (lod_dither_discard(in.clip_position.xy, crossfade_factor)) {
        discard;
    }
#endif
    var surface = sample_pbr_surface(in);
    if (material_double_sided() && !front_facing) {
        surface.normal = -surface.normal;
    }
    let coverage = alpha_coverage(surface, in);

    var out: DepthNormalOutput;
    out.normal = gbuffer_pack_normal(surface.normal, surface.lightmap_uv);
    out.metallic_roughness = gbuffer_pack_mr(vec2<f32>(surface.metallic, surface.roughness), surface.occlusion);
#ifdef ALPHA_TO_COVERAGE
    out.coverage = coverage;
#endif
    return out;
}

// The position on the screen, with y down, that `world_position` projects to.
fn screen_uv(world_position: vec3<f32>) -> vec2<f32> {
    let clip = camera.view_proj * vec4<f32>(world_position, 1.0);
    let ndc = clip.xy / max(clip.w, EPSILON);
    return vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
}

@fragment
fn fs_forward_main(in: VertexOutput, @builtin(front_facing) front_facing: bool) -> ForwardOutput {
    let crossfade_factor: f32 = in.crossfade_factor;
#ifdef LOD_CROSSFADE
    if (lod_dither_discard(in.clip_position.xy, crossfade_factor)) {
        discard;
    }
#endif
    var surface = sample_pbr_surface(in);
    // A double-sided material's back faces receive the geometric normal
    // reversed so lighting treats them as facing the viewer. Single-sided
    // materials leave the flag off, so this branch never runs for them.
    if (material_double_sided() && !front_facing) {
        surface.normal = -surface.normal;
        surface.geo_normal = -surface.geo_normal;
        surface.clearcoat_normal = -surface.clearcoat_normal;
    }
    let coverage = alpha_coverage(surface, in);

    let view_dir = normalize(camera.camera_position - in.world_position);
    // The screen-space ambient occlusion darkens the ambient light alone. A
    // pass that does not read it binds a texel of 1.
    let occlusion = screen_occlusion(screen_uv(in.world_position));
    let color = pbr_radiance(surface, add_pbr_lighting(
        scale_pbr_lighting(shade_indirect(surface, view_dir, in.world_position, in.clip_position.xy), occlusion),
        shade_direct(surface, in.clip_position.xy, in.world_position, view_dir)));

    // Light and emissive (in nits) take the camera's exposure, as the
    // deferred lighting pass applies it.
    return forward_output(
        apply_vertex_media(in, vec4<f32>((color + surface.emissive) * camera.pre_exposure, surface.base_color.a)),
        coverage,
    );
}

// Scene-color snapshot bindings for the forward transmissive pass. The
// snapshot is the mip-pyramided copy of everything opaque (deferred lighting
// + forward opaque + skybox) taken by the scene_color_copy pass; rougher
// transmission reads blurrier mips. Only `fs_transmissive` uses the snapshot,
// which its pipeline binds beside the camera in group 0; the other entry
// points bind the camera alone there.
struct SceneColorParams {
    // Highest sampleable mip index of the snapshot pyramid.
    mip_max: f32,
    _pad0:   f32,
    _pad1:   f32,
    _pad2:   f32,
};
@group(0) @binding(1) var scene_color_texture: texture_2d<f32>;
@group(0) @binding(2) var scene_color_sampler: sampler;
@group(0) @binding(3) var<uniform> scene_color: SceneColorParams;

// Forward transmissive fragment entry (KHR_materials_transmission +
// KHR_materials_volume + KHR_materials_ior). Transmission is glass/liquid,
// not alpha blending: the pass renders opaquely (no blend state, depth
// write on) after the scene-color snapshot, and the "transparency" comes
// from sampling the opaque scene through the surface. Single snapshot, no
// recursion: transmissive surfaces see the opaque world but not each other
// (the accepted standard cut; Bevy's default does the same).
@fragment
fn fs_transmissive(in: VertexOutput, @builtin(front_facing) front_facing: bool) -> ForwardOutput {
    let crossfade_factor: f32 = in.crossfade_factor;
#ifdef LOD_CROSSFADE
    if (lod_dither_discard(in.clip_position.xy, crossfade_factor)) {
        discard;
    }
#endif
    var surface = sample_pbr_surface(in);
    if (material_double_sided() && !front_facing) {
        surface.normal = -surface.normal;
        surface.geo_normal = -surface.geo_normal;
        surface.clearcoat_normal = -surface.clearcoat_normal;
    }
    let coverage = alpha_coverage(surface, in);

    let view_dir = normalize(camera.camera_position - in.world_position);

    // Reflected lighting goes through the shared shading include, which
    // scales the diffuse terms by (1 - transmission): punctual lights keep
    // their specular glint on the glass while their diffuse contribution
    // shrinks by the transmitted fraction. Clearcoat/sheen/specular lobes
    // shade as usual.
    var color = pbr_radiance(surface, add_pbr_lighting(
        shade_indirect(surface, view_dir, in.world_position, in.clip_position.xy),
        shade_direct(surface, in.clip_position.xy, in.world_position, view_dir)));

    // Refract the view ray at the surface (KHR_materials_volume), march it
    // through `thickness` world units of the medium, and project the exit
    // point back to screen space to find which opaque texel shines through.
    // A thin-walled material (thickness 0) samples straight through at the
    // fragment's own position. Entering a denser medium (eta = 1/ior < 1)
    // cannot totally internally reflect, so `refract` never returns zero.
    let ior = max(material_ior(in), 1.0);
    let refracted = refract(-view_dir, surface.normal, 1.0 / ior);
    let exit_position = in.world_position + refracted * surface.thickness;
    let scene_uv = screen_uv(exit_position);

    // Rougher transmission reads a blurrier pyramid mip (the snapshot's
    // box-filtered chain stands in for GGX transmission roughness).
    let mip = surface.roughness * scene_color.mip_max;
    let transmitted = textureSampleLevel(scene_color_texture, scene_color_sampler, scene_uv, mip).rgb;

    // Beer-Lambert absorption along the refracted path through the volume
    // (KHR_materials_volume). attenuation_distance 0.0 is the serialized
    // spec default (+infinity): no absorption.
    let transmittance = beer_lambert(
        material_attenuation_color(in),
        material_attenuation_distance(in),
        surface.thickness,
    );

    // Compose per KHR_materials_transmission: the transmitted radiance is
    // tinted by base color, absorbed by the volume, passes only the
    // non-reflected (1 - F) fraction, and replaces the diffuse component of
    // the dielectric (1 - metallic) part in proportion to `transmission`.
    // The reflected specular lobe accumulated above stays.
    let n_dot_v = max(dot(surface.normal, view_dir), EPSILON);
    let fresnel = fresnel_schlick_color_f90(n_dot_v, surface_f0(surface), surface_f90(surface));
    let btdf = transmitted * surface.base_color.rgb * transmittance * (vec3<f32>(1.0) - fresnel);

    // The snapshot holds light the camera has already exposed; the reflected
    // light and emissive (in nits) take its exposure here.
    let exposed = (color + surface.emissive) * camera.pre_exposure;
    return forward_output(
        apply_vertex_media(in, vec4<f32>(
            exposed + btdf * surface.transmission * (1.0 - surface.metallic),
            surface.base_color.a,
        )),
        coverage,
    );
}
