
const PBR_TEXTURE_BASE_COLOR: u32 = 1u;
const PBR_TEXTURE_NORMAL: u32 = 2u;
const PBR_TEXTURE_METALLIC_ROUGHNESS: u32 = 4u;
const PBR_TEXTURE_EMISSIVE: u32 = 8u;
const PBR_TEXTURE_CLEARCOAT: u32 = 16u;
const PBR_TEXTURE_CLEARCOAT_NORMAL: u32 = 32u;
const PBR_TEXTURE_SHEEN_COLOR: u32 = 64u;
const PBR_TEXTURE_SPECULAR: u32 = 128u;
const PBR_TEXTURE_TRANSMISSION: u32 = 256u;
const PBR_TEXTURE_ANISOTROPY: u32 = 512u;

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
@group(3) @binding(2) var normal_texture: texture_2d<f32>;
@group(3) @binding(3) var mr_texture: texture_2d<f32>;
@group(3) @binding(4) var emissive_texture: texture_2d<f32>;
@group(3) @binding(5) var clearcoat_texture: texture_2d<f32>;
@group(3) @binding(6) var clearcoat_normal_texture: texture_2d<f32>;
@group(3) @binding(7) var sheen_color_texture: texture_2d<f32>;
@group(3) @binding(8) var specular_texture: texture_2d<f32>;
@group(3) @binding(9) var transmission_texture: texture_2d<f32>;
@group(3) @binding(10) var anisotropy_texture: texture_2d<f32>;
@group(3) @binding(11) var albedo_sampler: sampler;
@group(3) @binding(12) var normal_sampler: sampler;
@group(3) @binding(13) var mr_sampler: sampler;
@group(3) @binding(14) var emissive_sampler: sampler;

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

struct UvTangentBasis {
    t:     vec3<f32>,
    b:     vec3<f32>,
    valid: bool,
};

fn uv_tangent_basis(in: VertexOutput) -> UvTangentBasis {
    let n = normalize(in.world_normal);
    let source_t = normalize(in.world_tangent.xyz - n * dot(n, in.world_tangent.xyz));
    let source_b = normalize(cross(n, source_t)) * in.world_tangent.w;
    let sx = material.tiling.x;
    let sy = material.tiling.y;
    let safe_sx = select(1.0, sx, abs(sx) > 1e-6);
    let safe_sy = select(1.0, sy, abs(sy) > 1e-6);
    let c = cos(material.uv_rotation);
    let s = sin(material.uv_rotation);
    let t_raw = source_t * (c / safe_sx) - source_b * (s / safe_sy);
    let b_raw = source_t * (s / safe_sx) + source_b * (c / safe_sy);
    let t_len = length(t_raw);
    let b_len = length(b_raw);
    let valid = abs(sx) > 1e-6 && abs(sy) > 1e-6 && t_len > 1e-6 && b_len > 1e-6;
    return UvTangentBasis(t_raw / max(t_len, 1e-6), b_raw / max(b_len, 1e-6), valid);
}

fn normal_from_map(in: VertexOutput, uv: vec2<f32>) -> vec3<f32> {
    var tangent_normal = textureSample(normal_texture, normal_sampler, uv).rgb * 2.0 - 1.0;
    tangent_normal = vec3<f32>(tangent_normal.xy * material.normal_scale, tangent_normal.z);
    let basis = uv_tangent_basis(in);
    if (!basis.valid) {
        return normalize(in.world_normal);
    }
    return normalize(
        basis.t * tangent_normal.x
        + basis.b * tangent_normal.y
        + normalize(in.world_normal) * tangent_normal.z
    );
}

fn clearcoat_normal_from_map(in: VertexOutput, uv: vec2<f32>) -> vec3<f32> {
    let tangent_normal = textureSample(clearcoat_normal_texture, normal_sampler, uv).rgb * 2.0 - 1.0;
    let basis = uv_tangent_basis(in);
    if (!basis.valid) {
        return normalize(in.world_normal);
    }
    return normalize(
        basis.t * tangent_normal.x
        + basis.b * tangent_normal.y
        + normalize(in.world_normal) * tangent_normal.z
    );
}

fn sample_pbr_surface(in: VertexOutput) -> PbrSurface {
    let uv = surface_uv(in);

    var base = material.base_color;
    if (has_texture(PBR_TEXTURE_BASE_COLOR)) {
        base = base * textureSample(albedo_texture, albedo_sampler, uv);
    }
    base = base * in.color;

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
    if (has_texture(PBR_TEXTURE_METALLIC_ROUGHNESS)) {
        let sampled_occlusion = textureSample(mr_texture, mr_sampler, uv).r;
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
            clearcoat = clearcoat * textureSample(clearcoat_texture, mr_sampler, uv).r;
        }
        if (has_texture(PBR_TEXTURE_CLEARCOAT)) {
            clearcoat_roughness = clearcoat_roughness * textureSample(clearcoat_texture, mr_sampler, uv).g;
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
            sheen_color = sheen_color * textureSample(sheen_color_texture, albedo_sampler, uv).rgb;
        }
        if (has_texture(PBR_TEXTURE_SHEEN_COLOR)) {
            sheen_roughness = sheen_roughness * textureSample(sheen_color_texture, albedo_sampler, uv).a;
        }
    }

    // Specular lobe (KHR_materials_specular + KHR_materials_ior). Gated on the
    // material flag so materials without the lobe keep the classic 0.04 / 1.0
    // dielectric reflectance and shade byte-identically. The combined map
    // carries the F0 tint in RGB and the strength in A. Per the KHR
    // spec the strength scales both F0 and the grazing reflectance F90.
    var specular_f0 = vec3<f32>(0.04);
    var specular_f90 = 1.0;
    if ((material.texture_flags.y & MATERIAL_SPECULAR) != 0u) {
        var f0_tint = material.specular_color;
        var strength = material.specular_factor;
        if (has_texture(PBR_TEXTURE_SPECULAR)) {
            let spec_sample = textureSample(specular_texture, albedo_sampler, uv);
            f0_tint = f0_tint * spec_sample.rgb;
            strength = strength * spec_sample.a;
        }
        specular_f0 = min(f0_from_ior(material.ior) * f0_tint, vec3<f32>(1.0)) * strength;
        specular_f90 = strength;
    }

    // Transmission + volume (KHR_materials_transmission / _volume). Gated on
    // the material flag; the packed volume map stores transmission in R and
    // thickness in G.
    var transmission = 0.0;
    var thickness = 0.0;
    if ((material.texture_flags.y & MATERIAL_TRANSMISSION) != 0u) {
        transmission = material.transmission_factor;
        if (has_texture(PBR_TEXTURE_TRANSMISSION)) {
            transmission = transmission * textureSample(transmission_texture, mr_sampler, uv).r;
        }
        thickness = material.thickness;
        if (has_texture(PBR_TEXTURE_TRANSMISSION)) {
            thickness = thickness * textureSample(transmission_texture, mr_sampler, uv).g;
        }
    }

    // Anisotropy lobe (KHR_materials_anisotropy). Gated on the material flag so
    // isotropic materials (flag clear) never build the tangent frame, leave
    // these fields at rest and shade through the standard specular path
    // bit-for-bit. The direction defaults to the surface tangent (1, 0); an
    // authored texture overrides it (RG = tangent-space direction, B = per-texel
    // strength) and `anisotropy_rotation` rotates it within the tangent plane
    // (KHR rotation matrix). The authored tangent frame is adjusted for the
    // material UV transform and orthogonalized against the shading normal; a
    // degenerate frame falls back to isotropic (anisotropy 0).
    var anisotropy = 0.0;
    var aniso_t = vec3<f32>(0.0);
    if ((material.texture_flags.y & MATERIAL_ANISOTROPY) != 0u) {
        var strength = material.anisotropy_strength;
        var direction = vec2<f32>(1.0, 0.0);
        if (has_texture(PBR_TEXTURE_ANISOTROPY)) {
            let aniso_sample = textureSample(anisotropy_texture, mr_sampler, uv);
            direction = aniso_sample.rg * 2.0 - 1.0;
            strength = strength * aniso_sample.b;
        }
        let c = cos(material.anisotropy_rotation);
        let sn = sin(material.anisotropy_rotation);
        direction = vec2<f32>(c * direction.x - sn * direction.y, sn * direction.x + c * direction.y);
        let basis = uv_tangent_basis(in);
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
