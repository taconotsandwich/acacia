// pbr/lighting.wgsl - Deferred lighting pass: rebuilds each pixel's PBR
// surface from the G-buffer and shades it through pbr/shading, as forward
// PBR does.
#import "../common/math.wgsl"
#import "../common/uniforms.wgsl"
#import "../common/instance.wgsl"
#import "../common/screen_uv.wgsl"
#import "../light/types.wgsl"
#import "brdf.wgsl"
#import "../fullscreen.wgsl"
#import "gbuffer_encode.wgsl"

// The camera is group 0 and the lighting group 1, as in every lit pass.
// GBuffer textures - group 2. The depth is the single-sampled depth
// buffer: under multisampling, its resolve (each pixel's nearest sample).
@group(2) @binding(0) var gbuffer_albedo_texture: texture_2d<u32>;
@group(2) @binding(1) var gbuffer_normal_texture: texture_2d<u32>;
@group(2) @binding(2) var gbuffer_metallic_roughness: texture_2d<u32>;
@group(2) @binding(3) var gbuffer_emissive: texture_2d<f32>;
@group(2) @binding(4) var gbuffer_sampler: sampler;
@group(2) @binding(5) var gbuffer_depth: texture_depth_2d;
// The shading model header and extension slab, under multisampling the
// value of each pixel's nearest sample.
@group(2) @binding(6) var gbuffer_model: texture_2d<u32>;
// Persistent instance table supplying each pixel's GI row, render layers,
// and per-receiver flags through the 1-based slot packed in `albedo.zw`
// (unless `model.r` selects `SHADING_MODEL_INLINE_LAYERS`).
@group(2) @binding(7) var<storage, read> deferred_instances: array<InstanceData>;


#import "shading/direct.wgsl"
#import "shading/indirect.wgsl"

fn reconstruct_world_position(uv: vec2<f32>, depth: f32, inv_vp: mat4x4<f32>) -> vec3<f32> {
    return unproject_pos(inv_vp, uv, depth);
}

#ifdef HAS_SHADOWS
// Orient and validate the quad-derivative geometric normal computed before
// `discard`, falling back to `fallback` at silhouette or grazing depth jumps.
fn resolve_geometric_normal(raw: vec3<f32>, view_dir: vec3<f32>, fallback: vec3<f32>) -> vec3<f32> {
    let len2 = dot(raw, raw);
    if len2 <= 1e-12 {
        return fallback;
    }
    var n = raw * inverseSqrt(len2);
    if abs(dot(n, view_dir)) < 0.05 {
        return fallback;
    }
    if dot(n, view_dir) < 0.0 {
        n = -n;
    }
    return n;
}
#endif

struct DeferredLightingOutput {
    @location(0) color: vec4<f32>,
#ifdef HAS_SSS_SPLIT
    @location(1) irradiance: vec4<f32>,
#endif
};

@fragment
fn fs_main(in: FullscreenOutput) -> DeferredLightingOutput {
    let depth = textureLoad(gbuffer_depth, vec2<i32>(in.position.xy), 0);
    let pixel = vec2<i32>(in.position.xy);
    let packed_albedo = textureLoad(gbuffer_albedo_texture, pixel, 0);
    let albedo = gbuffer_albedo(packed_albedo);
    let packed_normal = textureLoad(gbuffer_normal_texture, pixel, 0);
    let normal_sample = gbuffer_normal(packed_normal);
    let mr = gbuffer_mr(textureLoad(gbuffer_metallic_roughness, pixel, 0));
    let emissive_sample = textureSample(gbuffer_emissive, gbuffer_sampler, in.uv);
    let model = textureLoad(gbuffer_model, vec2<i32>(in.position.xy), 0);
    let world_pos = reconstruct_world_position(in.uv, depth, camera.inv_view_proj);
#ifdef HAS_SHADOWS
    var geo_raw = vec3<f32>(0.0);
    if shadow_uniforms.cascade_count > 0u && shadow_uniforms.filter_mode != 0u {
        geo_raw = cross(dpdy(world_pos), dpdx(world_pos));
    }
#endif
    // The far plane holds no surface, and `hdr` keeps the clear there. A
    // multisampled pass also depth tests the triangle against each sample,
    // so its edges keep the clear where their samples saw none. Nothing
    // after this needs derivatives, which a discard makes non-uniform.
    if depth >= 1.0 {
        discard;
    }
    let packed_meta = gbuffer_gi(packed_albedo);
    var receiver_gi = 0u;
    var receiver_layers = 1u;
    var receiver_receive_shadows = 1u;
    if gbuffer_header_model(model.r) == SHADING_MODEL_INLINE_LAYERS {
        receiver_layers = packed_meta;
    } else {
        let receiver_slot = packed_meta & GBUFFER_RECEIVER_SLOT_MASK;
        if receiver_slot > 0u && (receiver_slot - 1u) < arrayLength(&deferred_instances) {
            let receiver = deferred_instances[receiver_slot - 1u];
            let no_lightmap = (packed_meta & GBUFFER_RECEIVER_NO_LIGHTMAP) != 0u;
            receiver_gi = select(receiver.gi_index, 0u, no_lightmap);
            receiver_layers = receiver.layer_mask;
            receiver_receive_shadows = select(1u, 0u, (receiver.flags & INSTANCE_FLAG_NO_RECEIVE_SHADOWS) != 0u);
        }
    }
    let base = pbr_surface_base(
        vec4<f32>(albedo.rgb, 1.0),
        normal_sample,
        mr.r,
        max(mr.g, 0.04),
        mr.z,
        emissive_sample.rgb,
        decode_dielectric_f0(albedo.a),
        receiver_layers,
    );
    var surface = decode_gbuffer_slab(base, model, emissive_sample.a);
    surface.gi_index = receiver_gi;
    surface.lightmap_uv = gbuffer_lightmap_uv(packed_normal);
    surface.receive_shadows = receiver_receive_shadows;

    let view_dir = normalize(camera.camera_position - world_pos);
#ifdef HAS_SHADOWS
    if shadow_uniforms.cascade_count > 0u && shadow_uniforms.filter_mode != 0u && surface.receive_shadows != 0u {
        surface.geo_normal = resolve_geometric_normal(geo_raw, view_dir, surface.normal);
    }
#endif

    // The screen-space ambient occlusion darkens the ambient light alone.
    let ambient = scale_pbr_lighting(shade_indirect(surface, view_dir, world_pos, in.position.xy), screen_occlusion(in.uv));

    // `hdr` holds cd/m² × pre_exposure: direct and probe light take the
    // camera's exposure here, while the G-buffer already holds emissive in
    // nits × pre_exposure.
    let direct = shade_direct(surface, in.position.xy, world_pos, view_dir);
    let light = add_pbr_lighting(ambient, direct);
    var output: DeferredLightingOutput;
#ifdef HAS_SSS_SPLIT
    let mask = surface_subsurface_mask(surface);
    if mask == 0.0 {
        // Ineligible pixels use the ordinary expression, avoiding a split
        // round-trip even when another material in this output scatters.
        let color = pbr_radiance(surface, light) * camera.pre_exposure + surface.emissive;
        output.color = vec4<f32>(min(color, vec3<f32>(HALF_MAX)), 1.0);
        output.irradiance = vec4<f32>(0.0);
        return output;
    }
    let diffuse = light.diffuse_irradiance * camera.pre_exposure;
    var sharp = light.specular * camera.pre_exposure + surface.emissive
        + diffuse * surface.base_color.rgb * (1.0 - mask);
    if any(light.transmitted_irradiance != vec3<f32>(0.0)) {
        sharp += light.transmitted_irradiance * surface.base_color.rgb * camera.pre_exposure;
    }
    output.color = vec4<f32>(min(sharp, vec3<f32>(HALF_MAX)), 1.0);
    output.irradiance = vec4<f32>(min(diffuse * mask, vec3<f32>(HALF_MAX)), mask);
#else
    let color = pbr_radiance(surface, light) * camera.pre_exposure + surface.emissive;
    output.color = vec4<f32>(min(color, vec3<f32>(HALF_MAX)), 1.0);
#endif
    return output;
}
