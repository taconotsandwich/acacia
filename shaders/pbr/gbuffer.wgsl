// pbr/gbuffer.wgsl - Geometry buffer and transparent forward PBR rendering
#import "../common/uniforms.wgsl"
#import "../common/vertex.wgsl"
#import "brdf.wgsl"
#import "../light/types.wgsl"

#ifdef LOD_CROSSFADE
#import "../common/lod_dither.wgsl"
#endif

#import "gbuffer_material.wgsl"
#import "gbuffer_lighting.wgsl"
#import "forward_lighting.wgsl"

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
    }
    alpha_discard(surface);

    out.albedo = surface.base_color;
    out.normal = vec4<f32>(surface.normal, surface.occlusion);
    out.metallic_roughness = vec2<f32>(surface.metallic, surface.roughness);

    // Pack NDC depth [0,1] into the emissive alpha channel so the deferred
    // lighting pass can reconstruct world position without needing a depth
    // texture binding (Depth32Float cannot bind as Float { filterable }).
    //
    // In a fragment shader `@builtin(position)` is the framebuffer position:
    // `.z` is already the NDC depth in [0,1] and `.w` is the interpolated
    // `1/clip.w`. Dividing `.z` by `.w` therefore yields `z_ndc * clip.w`, not
    // the depth, which corrupts world-position reconstruction (and breaks
    // shadow sampling). The framebuffer `.z` is exactly the value we want.
    let ndc_depth = in.clip_position.z;
    // Emissive is in nits; it is stored exposed, as `hdr` will hold it.
    out.emissive = vec4<f32>(surface.emissive * camera.pre_exposure, ndc_depth);

    return out;
}

@fragment
fn fs_forward_main(in: VertexOutput, @builtin(front_facing) front_facing: bool) -> @location(0) vec4<f32> {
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
        surface.clearcoat_normal = -surface.clearcoat_normal;
    }
    alpha_discard(surface);

    let color = pbr_forward_lighting(surface, in.world_position, camera.camera_position);

    // Light and emissive (in nits) take the camera's exposure, as the
    // deferred lighting pass applies it.
    return vec4<f32>((color + surface.emissive) * camera.pre_exposure, surface.base_color.a);
}

// Scene-color snapshot bindings for the forward transmissive pass. The
// snapshot is the mip-pyramided copy of everything opaque (deferred lighting
// + forward opaque + skybox) taken by the scene_color_copy pass; rougher
// transmission reads blurrier mips. Only `fs_transmissive` uses the snapshot
// bindings in scene group 1; the other entry points use their own scene layout.
struct SceneColorParams {
    // Highest sampleable mip index of the snapshot pyramid.
    mip_max: f32,
    _pad0:   f32,
    _pad1:   f32,
    _pad2:   f32,
};
@group(1) @binding(1) var scene_color_texture: texture_2d<f32>;
@group(1) @binding(2) var scene_color_sampler: sampler;
@group(1) @binding(3) var<uniform> scene_color: SceneColorParams;

// Forward transmissive fragment entry (KHR_materials_transmission +
// KHR_materials_volume + KHR_materials_ior). Transmission is glass/liquid,
// not alpha blending: the pass renders opaquely (no blend state, depth
// write on) after the scene-color snapshot, and the "transparency" comes
// from sampling the opaque scene through the surface. Single snapshot, no
// recursion: transmissive surfaces see the opaque world but not each other
// (the accepted standard cut; Bevy's default does the same).
@fragment
fn fs_transmissive(in: VertexOutput, @builtin(front_facing) front_facing: bool) -> @location(0) vec4<f32> {
    let crossfade_factor: f32 = in.crossfade_factor;
#ifdef LOD_CROSSFADE
    if (lod_dither_discard(in.clip_position.xy, crossfade_factor)) {
        discard;
    }
#endif
    var surface = sample_pbr_surface(in);
    if (material_double_sided() && !front_facing) {
        surface.normal = -surface.normal;
        surface.clearcoat_normal = -surface.clearcoat_normal;
    }
    alpha_discard(surface);

    let view_dir = normalize(camera.camera_position - in.world_position);

    // Reflected lighting reuses the shared lobe path. `pbr_light` already
    // scales its diffuse term by (1 - transmission), so punctual lights keep
    // their specular glint on the glass while their diffuse contribution
    // shrinks by the transmitted fraction; the ambient diffuse term is scaled
    // to match. Clearcoat/sheen/specular lobes shade as usual.
    var color = vec3<f32>(0.03) * surface.base_color.rgb * surface.occlusion
        * (1.0 - surface.transmission);
    for (var i = 0u; i < light_buffer.count; i = i + 1u) {
        color = color + pbr_light(surface, light_buffer.lights[i], view_dir, in.world_position);
    }

    // Refract the view ray at the surface (KHR_materials_volume), march it
    // through `thickness` world units of the medium, and project the exit
    // point back to screen space to find which opaque texel shines through.
    // A thin-walled material (thickness 0) samples straight through at the
    // fragment's own position. Entering a denser medium (eta = 1/ior < 1)
    // cannot totally internally reflect, so `refract` never returns zero.
    let ior = max(material.ior, 1.0);
    let refracted = refract(-view_dir, surface.normal, 1.0 / ior);
    let exit_position = in.world_position + refracted * surface.thickness;
    let exit_clip = camera.view_proj * vec4<f32>(exit_position, 1.0);
    let exit_ndc = exit_clip.xy / max(exit_clip.w, EPSILON);
    let scene_uv = vec2<f32>(exit_ndc.x * 0.5 + 0.5, 0.5 - exit_ndc.y * 0.5);

    // Rougher transmission reads a blurrier pyramid mip (the snapshot's
    // box-filtered chain stands in for GGX transmission roughness).
    let mip = surface.roughness * scene_color.mip_max;
    let transmitted = textureSampleLevel(scene_color_texture, scene_color_sampler, scene_uv, mip).rgb;

    // Beer-Lambert absorption along the refracted path through the volume
    // (KHR_materials_volume). attenuation_distance 0.0 is the serialized
    // spec default (+infinity): no absorption.
    let transmittance = beer_lambert(
        material.attenuation_color,
        material.attenuation_distance,
        surface.thickness,
    );

    // Compose per KHR_materials_transmission: the transmitted radiance is
    // tinted by base color, absorbed by the volume, passes only the
    // non-reflected (1 - F) fraction, and replaces the diffuse component of
    // the dielectric (1 - metallic) part in proportion to `transmission`.
    // The reflected specular lobe accumulated above stays.
    let n_dot_v = max(dot(surface.normal, view_dir), EPSILON);
    let f0 = mix(surface.specular_f0, surface.base_color.rgb, surface.metallic);
    let f90 = surface.specular_f90 + (1.0 - surface.specular_f90) * surface.metallic;
    let fresnel = fresnel_schlick_color_f90(n_dot_v, f0, f90);
    let btdf = transmitted * surface.base_color.rgb * transmittance * (vec3<f32>(1.0) - fresnel);

    // The snapshot holds light the camera has already exposed; the reflected
    // light and emissive (in nits) take its exposure here.
    let exposed = (color + surface.emissive) * camera.pre_exposure;
    return vec4<f32>(
        exposed + btdf * surface.transmission * (1.0 - surface.metallic),
        surface.base_color.a,
    );
}
