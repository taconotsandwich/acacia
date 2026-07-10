// pbr/gbuffer.wgsl - Geometry buffer and transparent forward PBR rendering
#import "../common/uniforms.wgsl"
#import "../common/vertex.wgsl"
#import "brdf.wgsl"
#import "../light/types.wgsl"

#ifdef LOD_CROSSFADE
#import "../common/lod_dither.wgsl"
#endif

const PBR_TEXTURE_BASE_COLOR: u32 = 1u;
const PBR_TEXTURE_NORMAL: u32 = 2u;
const PBR_TEXTURE_METALLIC_ROUGHNESS: u32 = 4u;
const PBR_TEXTURE_OCCLUSION: u32 = 8u;
const PBR_TEXTURE_EMISSIVE: u32 = 16u;
const PBR_TEXTURE_ALPHA: u32 = 32u;
// Clearcoat lobe texture-ready bits (slots 6-8). Mirror the
// PBR_TEXTURE_CLEARCOAT* constants in crates/acacia-material/src/material.rs.
const PBR_TEXTURE_CLEARCOAT: u32 = 64u;
const PBR_TEXTURE_CLEARCOAT_ROUGHNESS: u32 = 128u;
const PBR_TEXTURE_CLEARCOAT_NORMAL: u32 = 256u;
// Sheen lobe texture-ready bits (slots 9-10). Mirror the PBR_TEXTURE_SHEEN_*
// constants in crates/acacia-material/src/material.rs.
const PBR_TEXTURE_SHEEN_COLOR: u32 = 512u;
const PBR_TEXTURE_SHEEN_ROUGHNESS: u32 = 1024u;
// Specular / transmission / volume / anisotropy texture-ready bits (slots
// 11-14). Mirror the PBR_TEXTURE_SPECULAR / _TRANSMISSION / _THICKNESS /
// _ANISOTROPY constants in crates/acacia-material/src/material.rs. These four
// slots share the single `ext_sampler` binding (26) to stay inside the
// 16-sampler fragment budget.
const PBR_TEXTURE_SPECULAR: u32 = 2048u;
const PBR_TEXTURE_TRANSMISSION: u32 = 4096u;
const PBR_TEXTURE_THICKNESS: u32 = 8192u;
const PBR_TEXTURE_ANISOTROPY: u32 = 16384u;

// Material flag bits live in texture_flags.y (the material_flags word),
// distinct from the texture-ready bits in texture_flags.x. Clearcoat, sheen,
// transmission, specular, and anisotropy are all live forward lobes.
// This list MUST stay in lockstep with the MATERIAL_FLAG_* constants in
// crates/acacia-material/src/material.rs (identical bit values).
const MATERIAL_DOUBLE_SIDED: u32 = 1u;
const MATERIAL_CLEARCOAT: u32 = 2u;
const MATERIAL_SHEEN: u32 = 4u;
const MATERIAL_TRANSMISSION: u32 = 8u;
const MATERIAL_SPECULAR: u32 = 16u;
const MATERIAL_ANISOTROPY: u32 = 32u;

struct GBufferOutput {
    @location(0) albedo: vec4<f32>,
    @location(1) normal: vec4<f32>,
    @location(2) metallic_roughness: vec2<f32>,
    // alpha channel stores NDC depth [0,1] so deferred lighting can
    // reconstruct world position without needing a depth texture binding
    // (Depth32Float textures cannot be bound as Float { filterable: true }).
    @location(3) emissive: vec4<f32>,
};

struct PbrMaterialUniforms {
    base_color:      vec4<f32>,
    metallic:        f32,
    roughness:       f32,
    alpha_cutoff:    f32,
    _padding0:       f32,
    emissive_color:  vec3<f32>,
    _padding1:       f32,
    tiling:          vec2<f32>,
    offset:          vec2<f32>,
    normal_scale:    f32,
    occlusion_strength: f32,
    emissive_strength:  f32,
    uv_rotation:     f32,
    texture_flags:   vec4<u32>,
    // Material-extension lobe block (bytes 96..176), five std140 16-byte
    // slots mirroring the Rust `PbrMaterialUniforms`. Clearcoat, sheen,
    // specular, transmission/volume, and anisotropy are all live, each gated on
    // its `texture_flags.y` bit so materials without the lobe never read the
    // fields and the deferred G-buffer output stays byte-identical.
    clearcoat_factor:     f32,
    clearcoat_roughness:  f32,
    anisotropy_strength:  f32,
    anisotropy_rotation:  f32,
    sheen_color:          vec3<f32>,
    sheen_roughness:      f32,
    specular_color:       vec3<f32>,
    specular_factor:      f32,
    attenuation_color:    vec3<f32>,
    attenuation_distance: f32,
    transmission_factor:  f32,
    thickness:            f32,
    ior:                  f32,
    _lobe_pad:            f32,
};

struct PbrSurface {
    base_color: vec4<f32>,
    normal:     vec3<f32>,
    metallic:   f32,
    roughness:  f32,
    occlusion:  f32,
    emissive:   vec3<f32>,
    // Clearcoat lobe. `clearcoat` is the coat strength (0 = no coat, so the
    // deferred path leaves these at rest). `clearcoat_normal` defaults to the
    // geometric normal and is only perturbed by an authored coat normal map.
    clearcoat:           f32,
    clearcoat_roughness: f32,
    clearcoat_normal:    vec3<f32>,
    // Sheen lobe. `sheen_color` is the sheen tint (black = no sheen, so the
    // deferred path leaves these at rest). `sheen_roughness` controls the
    // Charlie lobe width.
    sheen_color:         vec3<f32>,
    sheen_roughness:     f32,
    // Specular lobe (KHR_materials_specular + KHR_materials_ior).
    // `specular_f0` is the final dielectric normal-incidence reflectance
    // (ior-derived F0 * specular color * strength) and `specular_f90` the
    // grazing reflectance (the specular strength). They rest at the classic
    // 0.04 / 1.0, so `pbr_light` produces identical results for materials
    // without the lobe.
    specular_f0:         vec3<f32>,
    specular_f90:        f32,
    // Transmission + volume (KHR_materials_transmission / _volume).
    // `transmission` is the transmitted fraction of the dielectric diffuse
    // component; `thickness` the volume depth in world units under the
    // fragment. Both rest at 0.0 (opaque, thin-walled).
    transmission:        f32,
    thickness:           f32,
    // Anisotropy (KHR_materials_anisotropy). `anisotropy` is the signed
    // strength in [-1, 1] (0 = isotropic, so the deferred/standard path is
    // unchanged). `aniso_t` is the world-space anisotropy tangent direction,
    // already rotated and Gram-Schmidt orthogonalized against the shading
    // normal; it rests at (0,0,0) when the frame is isotropic or degenerate.
    anisotropy:          f32,
    aniso_t:             vec3<f32>,
};

@group(3) @binding(0) var<uniform> material: PbrMaterialUniforms;
@group(3) @binding(1) var albedo_texture: texture_2d<f32>;
@group(3) @binding(2) var albedo_sampler: sampler;
@group(3) @binding(3) var normal_texture: texture_2d<f32>;
@group(3) @binding(4) var normal_sampler: sampler;
@group(3) @binding(5) var emissive_texture: texture_2d<f32>;
@group(3) @binding(6) var emissive_sampler: sampler;
@group(3) @binding(7) var mr_texture: texture_2d<f32>;
@group(3) @binding(8) var mr_sampler: sampler;
@group(3) @binding(9) var occlusion_texture: texture_2d<f32>;
@group(3) @binding(10) var occlusion_sampler: sampler;
@group(3) @binding(11) var alpha_texture: texture_2d<f32>;
@group(3) @binding(12) var alpha_sampler: sampler;
@group(3) @binding(13) var clearcoat_texture: texture_2d<f32>;
@group(3) @binding(14) var clearcoat_sampler: sampler;
@group(3) @binding(15) var clearcoat_roughness_texture: texture_2d<f32>;
@group(3) @binding(16) var clearcoat_roughness_sampler: sampler;
@group(3) @binding(17) var clearcoat_normal_texture: texture_2d<f32>;
@group(3) @binding(18) var clearcoat_normal_sampler: sampler;
@group(3) @binding(19) var sheen_color_texture: texture_2d<f32>;
@group(3) @binding(20) var sheen_color_sampler: sampler;
@group(3) @binding(21) var sheen_roughness_texture: texture_2d<f32>;
@group(3) @binding(22) var sheen_roughness_sampler: sampler;
// Specular / transmission / volume / anisotropy maps (slots 11-14). These four
// textures deliberately share one sampler (`ext_sampler`, binding 26) instead
// of the per-slot pairing above: the fragment sampler budget is 16 and per-slot
// samplers would exhaust it, and all four maps are low-frequency masks that
// are always sampled with default linear/repeat state.
@group(3) @binding(23) var specular_texture: texture_2d<f32>;
@group(3) @binding(24) var transmission_texture: texture_2d<f32>;
@group(3) @binding(25) var thickness_texture: texture_2d<f32>;
@group(3) @binding(26) var ext_sampler: sampler;
@group(3) @binding(27) var anisotropy_texture: texture_2d<f32>;

fn has_texture(flag: u32) -> bool {
    return (material.texture_flags.x & flag) != 0u;
}

fn material_double_sided() -> bool {
    return (material.texture_flags.y & MATERIAL_DOUBLE_SIDED) != 0u;
}

fn surface_uv(in: VertexOutput) -> vec2<f32> {
    // glTF KHR_texture_transform composition (matrix = translation * rotation *
    // scale, applied to the uv coordinate): scale by tiling first, then rotate
    // about the uv-space origin (0,0), then translate by offset. Rotation uses
    // the KHR matrix R = [[c, -s], [s, c]] (u' = c*u - s*v, v' = s*u + c*v), i.e.
    // WGSL mat2x2(c, s, -s, c) * uv. At uv_rotation 0.0 this is exact identity
    // (c = 1, s = 0), so the default path stays byte-identical.
    let scaled = in.uv * material.tiling;
    let c = cos(material.uv_rotation);
    let s = sin(material.uv_rotation);
    let rotated = vec2<f32>(c * scaled.x - s * scaled.y, s * scaled.x + c * scaled.y);
    return rotated + material.offset;
}

fn normal_from_map(in: VertexOutput, uv: vec2<f32>) -> vec3<f32> {
    var tangent_normal = textureSample(normal_texture, normal_sampler, uv).rgb * 2.0 - 1.0;
    tangent_normal = vec3<f32>(tangent_normal.xy * material.normal_scale, tangent_normal.z);
    let dp1 = dpdx(in.world_position);
    let dp2 = dpdy(in.world_position);
    let duv1 = dpdx(uv);
    let duv2 = dpdy(uv);
    let det = duv1.x * duv2.y - duv1.y * duv2.x;
    let inv_det = 1.0 / max(abs(det), 1e-6) * sign(det);
    let tangent = normalize((dp1 * duv2.y - dp2 * duv1.y) * inv_det);
    let bitangent = normalize((dp2 * duv1.x - dp1 * duv2.x) * inv_det);
    let n = normalize(in.world_normal);
    return normalize(tangent * tangent_normal.x + bitangent * tangent_normal.y + n * tangent_normal.z);
}

// Reconstruct the clearcoat layer normal from its own tangent-space map. The
// coat has an independent normal (glTF KHR_materials_clearcoat), so it uses a
// dedicated texture and no base normal scale. Same derivative-based TBN as the
// base normal map.
fn clearcoat_normal_from_map(in: VertexOutput, uv: vec2<f32>) -> vec3<f32> {
    let tangent_normal = textureSample(clearcoat_normal_texture, clearcoat_normal_sampler, uv).rgb * 2.0 - 1.0;
    let dp1 = dpdx(in.world_position);
    let dp2 = dpdy(in.world_position);
    let duv1 = dpdx(uv);
    let duv2 = dpdy(uv);
    let det = duv1.x * duv2.y - duv1.y * duv2.x;
    let inv_det = 1.0 / max(abs(det), 1e-6) * sign(det);
    let tangent = normalize((dp1 * duv2.y - dp2 * duv1.y) * inv_det);
    let bitangent = normalize((dp2 * duv1.x - dp1 * duv2.x) * inv_det);
    let n = normalize(in.world_normal);
    return normalize(tangent * tangent_normal.x + bitangent * tangent_normal.y + n * tangent_normal.z);
}

// Screen-space derivative tangent frame for the anisotropy lobe. The forward
// vertex layout carries no tangent attribute, so the tangent and bitangent are
// reconstructed from the world-position / uv derivatives -- the same frame
// `normal_from_map` uses, factored out here so the anisotropy direction can be
// lifted into world space. `t`/`b` are individually normalized; `valid` is
// false when the uv gradient is degenerate (a mirrored seam, a zero-area
// projected triangle) and the caller must fall back to the isotropic path.
struct UvTangentBasis {
    t:     vec3<f32>,
    b:     vec3<f32>,
    valid: bool,
};

fn uv_tangent_basis(in: VertexOutput, uv: vec2<f32>) -> UvTangentBasis {
    let dp1 = dpdx(in.world_position);
    let dp2 = dpdy(in.world_position);
    let duv1 = dpdx(uv);
    let duv2 = dpdy(uv);
    let det = duv1.x * duv2.y - duv1.y * duv2.x;
    let inv_det = 1.0 / max(abs(det), 1e-6) * sign(det);
    let t_raw = (dp1 * duv2.y - dp2 * duv1.y) * inv_det;
    let b_raw = (dp2 * duv1.x - dp1 * duv2.x) * inv_det;
    let t_len = length(t_raw);
    let b_len = length(b_raw);
    let valid = abs(det) > 1e-8 && t_len > 1e-6 && b_len > 1e-6;
    return UvTangentBasis(t_raw / max(t_len, 1e-6), b_raw / max(b_len, 1e-6), valid);
}

fn sample_pbr_surface(in: VertexOutput) -> PbrSurface {
    let uv = surface_uv(in);

    var base = material.base_color;
    if (has_texture(PBR_TEXTURE_BASE_COLOR)) {
        base = base * textureSample(albedo_texture, albedo_sampler, uv);
    }
    base = base * in.color;
    if (has_texture(PBR_TEXTURE_ALPHA)) {
        base.a = base.a * textureSample(alpha_texture, alpha_sampler, uv).r;
    }

    var normal = normalize(in.world_normal);
    if (has_texture(PBR_TEXTURE_NORMAL)) {
        normal = normal_from_map(in, uv);
    }

    var metallic = material.metallic;
    var roughness = material.roughness;
    if (has_texture(PBR_TEXTURE_METALLIC_ROUGHNESS)) {
        let mr_sample = textureSample(mr_texture, mr_sampler, uv);
        // glTF convention: B = metallic, G = roughness.
        metallic = metallic * mr_sample.b;
        roughness = roughness * mr_sample.g;
    }

    var occlusion = 1.0;
    if (has_texture(PBR_TEXTURE_OCCLUSION)) {
        let sampled_occlusion = textureSample(occlusion_texture, occlusion_sampler, uv).r;
        occlusion = mix(1.0, sampled_occlusion, material.occlusion_strength);
    }

    var emissive = material.emissive_color * material.emissive_strength;
    if (has_texture(PBR_TEXTURE_EMISSIVE)) {
        emissive = emissive * textureSample(emissive_texture, emissive_sampler, uv).rgb;
    }

    // Clearcoat lobe. Gated on the material flag so the deferred path (flag
    // clear) never samples the coat textures and leaves these fields at rest,
    // keeping the G-buffer output byte-identical. The coat normal defaults to
    // the geometric normal, independent of any base normal map.
    var clearcoat = 0.0;
    var clearcoat_roughness = 0.0;
    var clearcoat_normal = normalize(in.world_normal);
    if ((material.texture_flags.y & MATERIAL_CLEARCOAT) != 0u) {
        clearcoat = material.clearcoat_factor;
        clearcoat_roughness = material.clearcoat_roughness;
        if (has_texture(PBR_TEXTURE_CLEARCOAT)) {
            clearcoat = clearcoat * textureSample(clearcoat_texture, clearcoat_sampler, uv).r;
        }
        if (has_texture(PBR_TEXTURE_CLEARCOAT_ROUGHNESS)) {
            clearcoat_roughness = clearcoat_roughness * textureSample(clearcoat_roughness_texture, clearcoat_roughness_sampler, uv).g;
        }
        if (has_texture(PBR_TEXTURE_CLEARCOAT_NORMAL)) {
            clearcoat_normal = clearcoat_normal_from_map(in, uv);
        }
    }

    // Sheen lobe. Gated on the material flag so the deferred path (flag clear)
    // never samples the sheen textures and leaves these fields at rest, keeping
    // the G-buffer output byte-identical. glTF KHR_materials_sheen packs the
    // sheen tint in the color texture's RGB and the sheen roughness in the
    // roughness texture's A channel.
    var sheen_color = vec3<f32>(0.0);
    var sheen_roughness = 0.0;
    if ((material.texture_flags.y & MATERIAL_SHEEN) != 0u) {
        sheen_color = material.sheen_color;
        sheen_roughness = material.sheen_roughness;
        if (has_texture(PBR_TEXTURE_SHEEN_COLOR)) {
            sheen_color = sheen_color * textureSample(sheen_color_texture, sheen_color_sampler, uv).rgb;
        }
        if (has_texture(PBR_TEXTURE_SHEEN_ROUGHNESS)) {
            sheen_roughness = sheen_roughness * textureSample(sheen_roughness_texture, sheen_roughness_sampler, uv).a;
        }
    }

    // Specular lobe (KHR_materials_specular + KHR_materials_ior). Gated on the
    // material flag so materials without the lobe keep the classic 0.04 / 1.0
    // dielectric reflectance and shade byte-identically. The combined map
    // carries the F0 tint in RGB and the strength in A (the loader binds the
    // spec's specular_color_texture here when both are authored). Per the KHR
    // spec the strength scales both F0 and the grazing reflectance F90.
    var specular_f0 = vec3<f32>(0.04);
    var specular_f90 = 1.0;
    if ((material.texture_flags.y & MATERIAL_SPECULAR) != 0u) {
        var f0_tint = material.specular_color;
        var strength = material.specular_factor;
        if (has_texture(PBR_TEXTURE_SPECULAR)) {
            let spec_sample = textureSample(specular_texture, ext_sampler, uv);
            f0_tint = f0_tint * spec_sample.rgb;
            strength = strength * spec_sample.a;
        }
        specular_f0 = min(f0_from_ior(material.ior) * f0_tint, vec3<f32>(1.0)) * strength;
        specular_f90 = strength;
    }

    // Transmission + volume (KHR_materials_transmission / _volume). Gated on
    // the material flag; the transmission map stores its factor in R and the
    // thickness map stores its factor in G (glTF channel conventions).
    var transmission = 0.0;
    var thickness = 0.0;
    if ((material.texture_flags.y & MATERIAL_TRANSMISSION) != 0u) {
        transmission = material.transmission_factor;
        if (has_texture(PBR_TEXTURE_TRANSMISSION)) {
            transmission = transmission * textureSample(transmission_texture, ext_sampler, uv).r;
        }
        thickness = material.thickness;
        if (has_texture(PBR_TEXTURE_THICKNESS)) {
            thickness = thickness * textureSample(thickness_texture, ext_sampler, uv).g;
        }
    }

    // Anisotropy lobe (KHR_materials_anisotropy). Gated on the material flag so
    // isotropic materials (flag clear) never build the tangent frame, leave
    // these fields at rest and shade through the standard specular path
    // bit-for-bit. The direction defaults to the surface tangent (1, 0); an
    // authored texture overrides it (RG = tangent-space direction, B = per-texel
    // strength) and `anisotropy_rotation` rotates it within the tangent plane
    // (KHR rotation matrix). The world tangent is lifted from the screen-space
    // derivative frame and Gram-Schmidt orthogonalized against the shading
    // normal; a degenerate frame falls back to isotropic (anisotropy 0).
    var anisotropy = 0.0;
    var aniso_t = vec3<f32>(0.0);
    if ((material.texture_flags.y & MATERIAL_ANISOTROPY) != 0u) {
        var strength = material.anisotropy_strength;
        var direction = vec2<f32>(1.0, 0.0);
        if (has_texture(PBR_TEXTURE_ANISOTROPY)) {
            let aniso_sample = textureSample(anisotropy_texture, ext_sampler, uv);
            direction = aniso_sample.rg * 2.0 - 1.0;
            strength = strength * aniso_sample.b;
        }
        let c = cos(material.anisotropy_rotation);
        let sn = sin(material.anisotropy_rotation);
        direction = vec2<f32>(c * direction.x - sn * direction.y, sn * direction.x + c * direction.y);
        let basis = uv_tangent_basis(in, uv);
        if (basis.valid) {
            var t_world = basis.t * direction.x + basis.b * direction.y;
            // Gram-Schmidt against the shading normal so the anisotropy tangent
            // lies in the tangent plane of the (possibly normal-mapped) normal.
            t_world = t_world - normal * dot(normal, t_world);
            let t_len = length(t_world);
            if (t_len > 1e-4) {
                aniso_t = t_world / t_len;
                anisotropy = clamp(strength, -1.0, 1.0);
            }
        }
    }

    return PbrSurface(
        base,
        normal,
        saturate(metallic),
        max(roughness, 0.04),
        saturate(occlusion),
        emissive,
        saturate(clearcoat),
        clearcoat_roughness,
        clearcoat_normal,
        max(sheen_color, vec3<f32>(0.0)),
        saturate(sheen_roughness),
        specular_f0,
        specular_f90,
        saturate(transmission),
        max(thickness, 0.0),
        anisotropy,
        aniso_t,
    );
}

fn alpha_discard(surface: PbrSurface) {
    if (material.alpha_cutoff > 0.0 && surface.base_color.a < material.alpha_cutoff) {
        discard;
    }
}

fn distance_attenuation(distance: f32, range: f32) -> f32 {
    if (range <= 0.0) {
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

fn pbr_light(surface: PbrSurface, light: GpuLight, view_dir: vec3<f32>, world_pos: vec3<f32>) -> vec3<f32> {
    let light_type = light.direction_type.w;
    let light_color = light.color_intensity.xyz * light.color_intensity.w;
    let normal = surface.normal;

    var light_dir: vec3<f32>;
    var attenuation: f32 = 1.0;

    if (light_type < 0.5) {
        light_dir = normalize(-light.direction_type.xyz);
    } else {
        let to_light = light.position_range.xyz - world_pos;
        let dist = length(to_light);
        light_dir = to_light / max(dist, EPSILON);
        attenuation = distance_attenuation(dist, light.position_range.w);

        if (light_type > 1.5) {
            let cos_angle = dot(-light_dir, normalize(light.direction_type.xyz));
            attenuation = attenuation * spot_attenuation(
                cos_angle,
                light.spot_angles.x,
                light.spot_angles.y,
            );
        }
    }

    let n_dot_l = max(dot(normal, light_dir), 0.0);
    // The clearcoat layer has its own normal, so it may face the light even
    // when the (normal-mapped) base layer does not. Only bail when neither
    // layer receives light; for a coat-free surface this reduces to the old
    // `n_dot_l <= 0` early-out (the coat normal equals the base normal).
    let coat_n_dot_l = max(dot(surface.clearcoat_normal, light_dir), 0.0);
    if (n_dot_l <= 0.0 && coat_n_dot_l <= 0.0) {
        return vec3<f32>(0.0);
    }

    let n_dot_v = max(dot(normal, view_dir), EPSILON);
    let half_vec = normalize(view_dir + light_dir);
    let n_dot_h = max(dot(normal, half_vec), 0.0);
    let h_dot_v = max(dot(half_vec, view_dir), 0.0);
    // Dielectric reflectance comes from the surface's specular lobe fields
    // (KHR_materials_specular / _ior). They rest at 0.04 / 1.0, so for
    // materials without the lobe both expressions reduce exactly to the
    // classic mix(0.04, base, metallic) with f90 = 1.
    let f0 = mix(surface.specular_f0, surface.base_color.rgb, surface.metallic);
    let f90 = surface.specular_f90 + (1.0 - surface.specular_f90) * surface.metallic;

    let f = fresnel_schlick_color_f90(h_dot_v, f0, f90);

    // Specular microfacet term. Anisotropic materials (KHR_materials_anisotropy)
    // stretch the highlight along the surface tangent frame via the Filament
    // anisotropic GGX D + height-correlated Smith V; the visibility term folds
    // in the 1/(4 NoV NoL) denominator, so no extra divide is applied. Isotropic
    // materials keep `surface.anisotropy == 0` (the flag never wrote the field,
    // or the tangent frame was degenerate) and take the standard Cook-Torrance
    // path bit-for-bit.
    var specular: vec3<f32>;
    if (surface.anisotropy != 0.0) {
        let alpha = surface.roughness * surface.roughness;
        let at = max(alpha * (1.0 + surface.anisotropy), 1e-4);
        let ab = max(alpha * (1.0 - surface.anisotropy), 1e-4);
        let aniso_t = surface.aniso_t;
        // aniso_t is unit-length and orthogonal to the normal, so {aniso_t,
        // aniso_b, normal} is an orthonormal frame -- exactly what the Filament
        // anisotropic lobe expects.
        let aniso_b = cross(normal, aniso_t);
        let da = d_ggx_anisotropic(at, ab, dot(aniso_t, half_vec), dot(aniso_b, half_vec), n_dot_h);
        let va = v_smith_ggx_correlated_anisotropic(
            at,
            ab,
            dot(aniso_t, view_dir),
            dot(aniso_b, view_dir),
            n_dot_v,
            dot(aniso_t, light_dir),
            dot(aniso_b, light_dir),
            n_dot_l,
        );
        specular = da * va * f;
    } else {
        let d = distribution_ggx(n_dot_h, surface.roughness);
        let g = geometry_smith(n_dot_v, n_dot_l, surface.roughness);
        specular = d * f * g / max(4.0 * n_dot_v * n_dot_l, EPSILON);
    }

    let ks = f;
    let kd = (vec3<f32>(1.0) - ks) * (1.0 - surface.metallic);
    // KHR_materials_transmission: the transmitted fraction replaces the
    // diffuse reflection; the specular lobe above is unaffected. Zero for
    // non-transmissive materials, leaving the diffuse term unchanged.
    let diffuse = kd * surface.base_color.rgb / PI * (1.0 - surface.transmission);

    // Base layer radiance (Cook-Torrance). `n_dot_l` clamps the back hemisphere
    // to zero, so a coat-only lit fragment contributes nothing here.
    var base = (diffuse + specular) * light_color * attenuation * n_dot_l;

    // Sheen lobe (Charlie D + Ashikhmin V, Filament / glTF KHR_materials_sheen)
    // over the base layer, for cloth and fabric. It uses the base surface normal
    // (no independent sheen normal). Scalar energy compensation, no DFG LUT: the
    // base layer is attenuated by `1 - max(sheen_color) * E(NoV, roughness)`
    // with a cheap analytic E (see `sheen_directional_albedo`), then the sheen
    // radiance is added on top. A black tint (deferred / sheen-free path) skips
    // the whole term and leaves the base untouched.
    let sheen_max = max(surface.sheen_color.r, max(surface.sheen_color.g, surface.sheen_color.b));
    if (sheen_max > 0.0) {
        let sheen_alpha = max(surface.sheen_roughness, 0.04);
        let sheen_d = d_charlie(n_dot_h, sheen_alpha);
        let sheen_v = v_ashikhmin(n_dot_v, n_dot_l);
        let sheen_radiance = surface.sheen_color * sheen_d * sheen_v
            * light_color * attenuation * n_dot_l;
        let albedo_scale = 1.0 - sheen_max * sheen_directional_albedo(n_dot_v, sheen_alpha);
        base = base * albedo_scale + sheen_radiance;
    }

    if (surface.clearcoat <= 0.0) {
        return base;
    }

    // Clearcoat: a thin dielectric coat over the base (Filament model). Fixed
    // F0 = 0.04 (IOR ~1.5), D_GGX with the coat roughness, V_Kelemen. The coat
    // uses its own normal for D and NoL. Energy conservation attenuates the
    // base layer by the coat Fresnel `Fcc`, then adds the coat lobe on top.
    let coat_n_dot_h = max(dot(surface.clearcoat_normal, half_vec), 0.0);
    let coat_l_dot_h = max(dot(light_dir, half_vec), 0.0);
    let coat_roughness = max(surface.clearcoat_roughness, 0.04);
    let fcc = fresnel_schlick_f90(coat_l_dot_h, 0.04, 1.0) * surface.clearcoat;
    let dc = distribution_ggx(coat_n_dot_h, coat_roughness);
    let vc = v_kelemen(coat_l_dot_h);
    let coat_specular = dc * vc * fcc;
    let coat = vec3<f32>(coat_specular) * light_color * attenuation * coat_n_dot_l;

    return base * (1.0 - fcc) + coat;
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
    out.emissive = vec4<f32>(surface.emissive, ndc_depth);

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

    let view_dir = normalize(camera.camera_position - in.world_position);
    var color = vec3<f32>(0.03) * surface.base_color.rgb * surface.occlusion;

    for (var i = 0u; i < light_buffer.count; i = i + 1u) {
        color = color + pbr_light(surface, light_buffer.lights[i], view_dir, in.world_position);
    }

    return vec4<f32>(color + surface.emissive, surface.base_color.a);
}

// Scene-color snapshot bindings for the forward transmissive pass. The
// snapshot is the mip-pyramided copy of everything opaque (deferred lighting
// + forward opaque + skybox) taken by the scene_color_copy pass; rougher
// transmission reads blurrier mips. Only `fs_transmissive` statically uses
// group 5, so pipelines built from the other entry points with 5-group
// layouts validate unchanged.
struct SceneColorParams {
    // Highest sampleable mip index of the snapshot pyramid.
    mip_max: f32,
    _pad0:   f32,
    _pad1:   f32,
    _pad2:   f32,
};
@group(5) @binding(0) var scene_color_texture: texture_2d<f32>;
@group(5) @binding(1) var scene_color_sampler: sampler;
@group(5) @binding(2) var<uniform> scene_color: SceneColorParams;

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
    color = color + btdf * surface.transmission * (1.0 - surface.metallic);

    return vec4<f32>(color + surface.emissive, surface.base_color.a);
}
