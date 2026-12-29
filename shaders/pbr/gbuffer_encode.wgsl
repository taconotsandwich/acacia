// pbr/gbuffer_encode.wgsl - The G-buffer encoding every geometry pass writes
// and the deferred lighting pass reads: albedo alpha holds the dielectric F0,
// the model target the shading model header and its extension slab, and the
// emissive alpha the slab's T.
//
// The model target (Rgba8Uint) holds the header in r (the model in bits 0-1,
// the extension in bits 2-3, the profile in bits 4-7) and the extension's
// E0-E2 in g, b and a. Terrain writes `SHADING_MODEL_INLINE_LAYERS` (model 3)
// so deferred lighting reads its 32-bit render-layer mask directly from
// `albedo.zw` instead of an `InstanceTable` slot.
//
// A Hair surface (model 1) carries no extension: its slab holds the strand
// specular in E0, the scatter in E1 and the shift in T, and the normal
// target holds its strand direction in place of the normal.
//
// An Eye surface (model 2) carries no extension either: its slab holds the
// iris normal in E0-E1 and the iris mask in E2, and the normal target its
// cornea's normal.
#import "../common/constants.wgsl"
#import "../common/gbuffer_codec.wgsl"
#import "shading/surface.wgsl"

// The Standard model with no extension: the header and slab are all zero.
const GBUFFER_MODEL_STANDARD: vec4<u32> = vec4<u32>(0u);

// The extension a Standard surface carries in its slab, at most one:
// - a coat holds its strength in E0, its normal in E1-E2 and its roughness
//   in T;
// - a sheen holds its color in E0-E2 and its roughness in T;
// - an anisotropy holds its signed strength in E0 and its tangent in E1-E2.

// The model target and emissive alpha of one surface.
struct GBufferSlab {
    model: vec4<u32>,
    t: f32,
};

// The dielectric F0 is stored as its square root, so that the default 0.04
// is exactly 51/255 and the brighter dielectrics keep a step of their own.
fn encode_dielectric_f0(f0: f32) -> f32 {
    return sqrt(clamp(f0, 0.0, 1.0));
}

fn decode_dielectric_f0(encoded: f32) -> f32 {
    return encoded * encoded;
}

fn encode_unorm8(x: f32) -> u32 {
    return u32(round(clamp(x, 0.0, 1.0) * 255.0));
}

fn decode_unorm8(x: u32) -> f32 {
    return f32(x) / 255.0;
}

// A signed byte centred on 128, so that 0 and +-1 are exact.
fn encode_snorm8(x: f32) -> u32 {
    return u32(round(clamp(x, -1.0, 1.0) * 127.0) + 128.0);
}

fn decode_snorm8(x: u32) -> f32 {
    return clamp((f32(x) - 128.0) / 127.0, -1.0, 1.0);
}

// A direction folded onto the octahedron, in [-1, 1] squared. The zero
// direction folds to the middle.
fn encode_octahedral(direction: vec3<f32>) -> vec2<f32> {
    let p = direction.xy / max(abs(direction.x) + abs(direction.y) + abs(direction.z), EPSILON);
    if direction.z >= 0.0 {
        return p;
    }
    let signs = select(vec2<f32>(-1.0), vec2<f32>(1.0), p >= vec2<f32>(0.0));
    return (vec2<f32>(1.0) - abs(p.yx)) * signs;
}

fn decode_octahedral(encoded: vec2<f32>) -> vec3<f32> {
    var direction = vec3<f32>(encoded, 1.0 - abs(encoded.x) - abs(encoded.y));
    let fold = max(-direction.z, 0.0);
    direction.x = direction.x + select(fold, -fold, direction.x >= 0.0);
    direction.y = direction.y + select(fold, -fold, direction.y >= 0.0);
    return normalize(direction);
}

fn encode_direction8(direction: vec3<f32>) -> vec2<u32> {
    let folded = encode_octahedral(direction);
    return vec2<u32>(encode_snorm8(folded.x), encode_snorm8(folded.y));
}

fn decode_direction8(encoded: vec2<u32>) -> vec3<f32> {
    return decode_octahedral(vec2<f32>(decode_snorm8(encoded.x), decode_snorm8(encoded.y)));
}

// One shared 15-bit payload for Standard/Eye: eight mask bits and seven
// normalized thickness bits. Every mapped half is finite NORMAL; none is a
// subnormal, infinity or NaN. Float targets resolve alpha from nearest depth.
fn encode_subsurface_payload(mask: f32, thickness: f32) -> f32 {
    let value = (encode_unorm8(mask) << 7u) | u32(round(clamp(thickness, 0.0, 1.0) * 127.0));
    let bits = select(0x0400u + value, 0x8400u + value - 30720u, value >= 30720u);
    return unpack2x16float(bits).x;
}

fn decode_subsurface_payload(t: f32) -> vec2<f32> {
    let bits = pack2x16float(vec2<f32>(t, 0.0)) & 65535u;
    let value = select(bits - 0x0400u, bits - 0x8400u + 30720u, bits >= 0x8000u);
    return vec2<f32>(f32(value >> 7u) / 255.0, f32(value & 127u) / 127.0);
}

// The slab of `surface`: a Hair one's strands, an Eye one's iris, or a
// Standard one carrying `extension`.
fn encode_gbuffer_slab(surface: PbrSurface, extension: u32) -> GBufferSlab {
    if surface.model == SHADING_MODEL_HAIR {
        let strands = vec2<u32>(encode_unorm8(surface.hair_specular), encode_unorm8(surface.hair_scatter));
        return GBufferSlab(vec4<u32>(SHADING_MODEL_HAIR, strands, 0u), surface.hair_shift);
    }
    if surface.model == SHADING_MODEL_EYE {
        let iris = encode_direction8(surface.clearcoat_normal);
        let profile = surface.subsurface_profile;
        let payload = select(0.0, encode_subsurface_payload(surface.subsurface_mask, surface.thickness), profile != 0u);
        return GBufferSlab(vec4<u32>(gbuffer_header(SHADING_MODEL_EYE, GBUFFER_EXTENSION_NONE, profile), iris, encode_unorm8(surface.iris_mask)), payload);
    }
    if extension == GBUFFER_EXTENSION_NONE && surface.subsurface_profile != 0u {
        return GBufferSlab(vec4<u32>(gbuffer_header(SHADING_MODEL_STANDARD, GBUFFER_EXTENSION_NONE, surface.subsurface_profile), 0u, 0u, 0u),
            encode_subsurface_payload(surface.subsurface_mask, surface.thickness));
    }
    let header = gbuffer_header(SHADING_MODEL_STANDARD, extension, 0u);
    if extension == GBUFFER_EXTENSION_COAT {
        let normal = encode_direction8(surface.clearcoat_normal);
        return GBufferSlab(
            vec4<u32>(header, encode_unorm8(surface.clearcoat), normal),
            surface.clearcoat_roughness,
        );
    }
    if extension == GBUFFER_EXTENSION_SHEEN {
        let color = surface.sheen_color;
        return GBufferSlab(
            vec4<u32>(header, encode_unorm8(color.r), encode_unorm8(color.g), encode_unorm8(color.b)),
            surface.sheen_roughness,
        );
    }
    if extension == GBUFFER_EXTENSION_ANISOTROPY {
        let tangent = encode_direction8(surface.aniso_t);
        return GBufferSlab(vec4<u32>(header, encode_snorm8(surface.anisotropy), tangent), 0.0);
    }
    return GBufferSlab(GBUFFER_MODEL_STANDARD, 0.0);
}

// `surface`, rebuilt with its lobes at rest, with the shading model and
// extension of the `model` target and emissive alpha `t` it was drawn with.
fn decode_gbuffer_slab(surface: PbrSurface, model: vec4<u32>, t: f32) -> PbrSurface {
    var decoded = surface;
    if gbuffer_header_model(model.r) == SHADING_MODEL_HAIR {
        // The normal target held the strand.
        decoded.model = SHADING_MODEL_HAIR;
        decoded.aniso_t = surface.normal;
        decoded.hair_specular = decode_unorm8(model.g);
        decoded.hair_scatter = decode_unorm8(model.b);
        decoded.hair_shift = t;
        return decoded;
    }
    if gbuffer_has_subsurface_payload(model.r) {
        let payload = decode_subsurface_payload(t);
        decoded.subsurface_profile = gbuffer_header_profile(model.r);
        decoded.subsurface_mask = payload.x;
        decoded.thickness = payload.y;
    }
    if gbuffer_header_model(model.r) == SHADING_MODEL_EYE {
        decoded.model = SHADING_MODEL_EYE;
        decoded.clearcoat_normal = decode_direction8(model.gb);
        decoded.iris_mask = decode_unorm8(model.a);
        return decoded;
    }
    let extension = gbuffer_header_extension(model.r);
    if extension == GBUFFER_EXTENSION_COAT {
        decoded.clearcoat = decode_unorm8(model.g);
        decoded.clearcoat_normal = decode_direction8(model.ba);
        decoded.clearcoat_roughness = t;
    } else if extension == GBUFFER_EXTENSION_SHEEN {
        decoded.sheen_color = vec3<f32>(decode_unorm8(model.g), decode_unorm8(model.b), decode_unorm8(model.a));
        decoded.sheen_roughness = t;
    } else if extension == GBUFFER_EXTENSION_ANISOTROPY {
        // The tangent lies in the plane of the stored normal, which the
        // eight bits of each only nearly keep.
        let tangent = decode_direction8(model.ba);
        let in_plane = tangent - surface.normal * dot(surface.normal, tangent);
        let length_in_plane = length(in_plane);
        if length_in_plane > 1e-4 {
            decoded.anisotropy = decode_snorm8(model.g);
            decoded.aniso_t = in_plane / length_in_plane;
        }
    }
    return decoded;
}
