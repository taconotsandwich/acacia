// pbr/lighting.wgsl - Deferred lighting pass with Cook-Torrance BRDF
#import "../common/math.wgsl"
#import "brdf.wgsl"
#import "../fullscreen.wgsl"

// GBuffer textures - group 0
// Note: binding 3 (depth) was removed. NDC depth is now packed into
// gbuffer_emissive.a by the GBuffer pass, avoiding Depth32Float binding issues.
@group(0) @binding(0) var gbuffer_albedo: texture_2d<f32>;
@group(0) @binding(1) var gbuffer_normal: texture_2d<f32>;
@group(0) @binding(2) var gbuffer_metallic_roughness: texture_2d<f32>;
@group(0) @binding(3) var gbuffer_emissive: texture_2d<f32>;
@group(0) @binding(4) var gbuffer_sampler: sampler;

// Camera uniforms - group 1 (re-declared here to use group 1 instead of
// the shared uniforms.wgsl group 0, since gbuffer occupies group 0)
struct CameraUniforms {
    view:            mat4x4<f32>,
    proj:            mat4x4<f32>,
    view_proj:       mat4x4<f32>,
    inv_view_proj:   mat4x4<f32>,
    camera_position: vec3<f32>,
    near:            f32,
    far:             f32,
    _padding:        vec3<f32>,
    inv_exposure:    f32,
};

@group(1) @binding(0)
var<uniform> camera: CameraUniforms;

// Light buffer - group 2 (re-declared here to use group 2 instead of
// the shared light/types.wgsl group 1)
struct GpuLight3D {
    position_range:  vec4<f32>,
    direction_type:  vec4<f32>,
    color_intensity: vec4<f32>,
    spot_angles:     vec4<f32>,
};

struct LightBuffer3D {
    count: u32,
    _pad0: u32,
    _pad1: u32,
    _pad2: u32,
    lights: array<GpuLight3D, 256>,
};

@group(2) @binding(0)
var<storage, read> light_buffer: LightBuffer3D;

// Optional: SSAO ambient occlusion - group 4
#ifdef HAS_SSAO
@group(4) @binding(0) var ao_texture: texture_2d<f32>;
@group(4) @binding(1) var ao_sampler: sampler;
#endif

// Optional: Volumetric lighting - group 5
#ifdef HAS_VOLUMETRICS
@group(5) @binding(0) var volumetric_texture: texture_2d<f32>;
@group(5) @binding(1) var volumetric_sampler: sampler;
#endif

// Optional: Image-based lighting (IBL) - group 6
//
// `ibl_prefilter` is a mip-mapped specular cube; each mip is the
// GGX-prefiltered convolution at a specific roughness. The shader picks
// the mip via `lod = roughness * (PREFILTER_MIP_COUNT - 1)`.
//
// `ibl_brdf_lut` is the 2D split-sum (scale, bias) LUT parameterised by
// `(NdotV, roughness)` -- the .rg channels are the split-sum factors,
// .ba are unused (the LUT is stored Rgba16Float because Rg16Float is
// not in the wgpu baseline storage format set).
#ifdef HAS_IBL
struct IblParams {
    // (mip_count - 1) so the shader can avoid a divide.
    mip_max: f32,
    // Multiplier on the IBL contribution. Matches the skybox intensity
    // so an HDR env-map can ramp without clipping the diffuse path.
    intensity: f32,
    _pad0: f32,
    _pad1: f32,
};

@group(6) @binding(0) var ibl_prefilter: texture_cube<f32>;
@group(6) @binding(1) var ibl_prefilter_sampler: sampler;
@group(6) @binding(2) var ibl_brdf_lut: texture_2d<f32>;
@group(6) @binding(3) var ibl_brdf_lut_sampler: sampler;
@group(6) @binding(4) var<uniform> ibl_params: IblParams;
// Cosine-convolved diffuse irradiance cube (stored as E/PI; sample in the
// surface normal direction). Built by `shaders/ibl/irradiance.wgsl`.
@group(6) @binding(5) var ibl_irradiance: texture_cube<f32>;
@group(6) @binding(6) var ibl_irradiance_sampler: sampler;
#endif

#import "lighting_shadows.wgsl"

fn distance_attenuation(distance: f32, range: f32) -> f32 {
    if range <= 0.0 {
        return 1.0;
    }
    let ratio = distance / range;
    let ratio2 = ratio * ratio;
    let ratio4 = ratio2 * ratio2;
    let falloff = saturate(1.0 - ratio4);
    return (falloff * falloff) / max(distance * distance, EPSILON);
}

fn spot_attenuation(cos_angle: f32, cos_inner: f32, cos_outer: f32) -> f32 {
    return saturate((cos_angle - cos_outer) / max(cos_inner - cos_outer, EPSILON));
}

fn reconstruct_world_position(uv: vec2<f32>, depth: f32, inv_vp: mat4x4<f32>) -> vec3<f32> {
    let ndc = vec4<f32>(uv * 2.0 - 1.0, depth, 1.0);
    let world = inv_vp * ndc;
    return world.xyz / world.w;
}

@fragment
fn fs_main(in: FullscreenOutput) -> @location(0) vec4<f32> {
    let albedo = textureSample(gbuffer_albedo, gbuffer_sampler, in.uv).rgb;
    let normal_sample = textureSample(gbuffer_normal, gbuffer_sampler, in.uv);
    let normal = normalize(normal_sample.rgb);
    let occlusion = normal_sample.a;
    let mr = textureSample(gbuffer_metallic_roughness, gbuffer_sampler, in.uv).rg;
    let metallic = mr.r;
    let roughness = max(mr.g, 0.04);

    // NDC depth is packed into emissive.a by the gbuffer pass (avoids binding
    // the Depth32Float attachment which cannot be sampled as Float).
    let emissive_sample = textureSample(gbuffer_emissive, gbuffer_sampler, in.uv);
    let emissive = emissive_sample.rgb;
    let depth = emissive_sample.a;
    let world_pos = reconstruct_world_position(in.uv, depth, camera.inv_view_proj);
    let view_dir = normalize(camera.camera_position - world_pos);
    let n_dot_v = max(dot(normal, view_dir), EPSILON);

    // Compute view-space depth for cascade selection
    let view_pos = camera.view * vec4<f32>(world_pos, 1.0);
    let view_depth = -view_pos.z;

    let f0 = mix(vec3<f32>(0.04), albedo, metallic);

    var lo = vec3<f32>(0.0);

    for (var i = 0u; i < light_buffer.count; i = i + 1u) {
        let light = light_buffer.lights[i];
        let light_type = light.direction_type.w;
        let light_color = light.color_intensity.xyz * light.color_intensity.w;

        var light_dir: vec3<f32>;
        var attenuation: f32 = 1.0;

        if light_type < 0.5 {
            light_dir = normalize(-light.direction_type.xyz);

            #ifdef HAS_SHADOWS
            if light.spot_angles.z >= 0.0 {
                attenuation = attenuation * sample_shadow(world_pos, view_depth, normal);
            }
            #endif
        } else {
            let to_light = light.position_range.xyz - world_pos;
            let dist = length(to_light);
            light_dir = to_light / max(dist, EPSILON);
            attenuation = distance_attenuation(dist, light.position_range.w);

            if light_type > 1.5 {
                let cos_angle = dot(-light_dir, normalize(light.direction_type.xyz));
                attenuation = attenuation * spot_attenuation(
                    cos_angle,
                    light.spot_angles.x,
                    light.spot_angles.y,
                );
            }

            #ifdef HAS_SHADOWS
            if light_type > 1.5 {
                attenuation = attenuation * sample_spot_shadow(world_pos, normal, light);
            } else {
                attenuation = attenuation * sample_point_shadow(world_pos, normal, light);
            }
            #endif
        }

        let n_dot_l = max(dot(normal, light_dir), 0.0);
        if n_dot_l <= 0.0 { continue; }

        let half_vec = normalize(view_dir + light_dir);
        let n_dot_h = max(dot(normal, half_vec), 0.0);
        let h_dot_v = max(dot(half_vec, view_dir), 0.0);

        let d = distribution_ggx(n_dot_h, roughness);
        let f = fresnel_schlick(h_dot_v, f0);
        let g = geometry_smith(n_dot_v, n_dot_l, roughness);

        let numerator = d * f * g;
        let denominator = 4.0 * n_dot_v * n_dot_l;
        let specular = numerator / max(denominator, EPSILON);

        let ks = f;
        let kd = (vec3<f32>(1.0) - ks) * (1.0 - metallic);
        let diffuse = kd * albedo / PI;

        lo = lo + (diffuse + specular) * light_color * attenuation * n_dot_l;
    }

    // emissive already sampled above (emissive.a holds packed NDC depth)
    var ambient = vec3<f32>(0.03) * albedo * occlusion;

#ifdef HAS_IBL
    // Image-based lighting via split-sum approximation:
    //
    //   L_specular ~= prefilter(R, roughness) * (F0 * scale + bias)
    //
    // where (scale, bias) come from the precomputed BRDF LUT keyed by
    // (NdotV, roughness). Replaces the flat 0.03 ambient when an IBL
    // environment is bound; the constant ambient is kept as a fallback
    // for entities lit without IBL (e.g. forward materials elsewhere in
    // the engine that don't share this code path).
    let reflect_dir = reflect(-view_dir, normal);
    let prefilter_lod = roughness * ibl_params.mip_max;
    let prefilter_color = textureSampleLevel(
        ibl_prefilter,
        ibl_prefilter_sampler,
        reflect_dir,
        prefilter_lod,
    ).rgb;
    let brdf_lut_uv = vec2<f32>(n_dot_v, roughness);
    let brdf = textureSampleLevel(
        ibl_brdf_lut,
        ibl_brdf_lut_sampler,
        brdf_lut_uv,
        0.0,
    ).rg;
    let ibl_specular = prefilter_color * (f0 * brdf.x + vec3<f32>(brdf.y));

    // Diffuse IBL: sample the cosine-convolved irradiance cube in the
    // surface normal direction. The cube already stores E/PI, so the
    // Lambertian outgoing radiance is just irradiance * albedo with the
    // energy-conserving (1 - F) factor.
    let diffuse_irradiance = textureSample(
        ibl_irradiance,
        ibl_irradiance_sampler,
        normal,
    ).rgb;
    let f_ibl = fresnel_schlick(n_dot_v, f0);
    let kd_ibl = (vec3<f32>(1.0) - f_ibl) * (1.0 - metallic);
    let ibl_diffuse = kd_ibl * diffuse_irradiance * albedo;

    ambient = (ibl_diffuse + ibl_specular) * occlusion * ibl_params.intensity;
#endif

#ifdef HAS_SSAO
    let ao = textureSample(ao_texture, ao_sampler, in.uv).r;
    ambient = ambient * ao;
#endif

    // Direct light is luminance, while probe irradiance must remain exposure-sensitive
    // until environments declare a unit; only authored emissive is display-referred.
    var color = ambient + lo + emissive * camera.inv_exposure;

#ifdef HAS_VOLUMETRICS
    let vol = textureSample(volumetric_texture, volumetric_sampler, in.uv);
    // Inscattered light is additive, transmittance is multiplicative
    color = color * (1.0 - vol.a) + vol.rgb;
#endif

    return vec4<f32>(color, 1.0);
}
