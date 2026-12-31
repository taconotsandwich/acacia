// pbr/shading/cookies.wgsl - 3D light cookie projection and IES photometric
// profile sampling over the shared `light_cookie_atlas` and `light_cookies`
// table. Reuses `lighting_lookup_sampler` (binding 19) so zero extra samplers
// or storage buffers are consumed.
#import "../../common/constants.wgsl"
#import "../../light/data.wgsl"
#import "lookup.wgsl"

#ifdef HAS_COOKIES
@group(1) @binding(26) var light_cookie_atlas: texture_2d<f32>;
@group(1) @binding(27) var<uniform> light_cookies: LightCookieTable;
#endif

fn sample_light_cookie(light: GpuLight3D, world_pos: vec3<f32>) -> vec3<f32> {
#ifdef HAS_COOKIES
    let slot = light.extra.y;
    if slot >= MAX_LIGHT_COOKIE_SLOTS {
        return vec3<f32>(1.0);
    }
    let rec = light_cookies.slots[slot];
    let light_type = light.direction_type.w;
    var uv = vec2<f32>(0.5, 0.5);
    if light_type < 0.5 {
        // Directional: tile across the light's plane, anchored at the node.
        let p = vec4<f32>(world_pos, 1.0);
        uv = fract(vec2<f32>(dot(rec.row0, p), dot(rec.row1, p)));
    } else if light_type < 1.5 {
        // Point: equirectangular (lat-long) projection in light-local space,
        // matching the atmosphere sky table convention: u = fract(atan2(z, x) / (2*pi)),
        // v = acos(y) / pi (+Y at top, -Y at bottom, unmirrored looking outward).
        let offset = world_pos - light.position_range.xyz;
        let len = length(offset);
        if len <= 1e-6 {
            return vec3<f32>(1.0);
        }
        let dir = offset / len;
        let local = vec3<f32>(dot(rec.row0.xyz, dir), dot(rec.row1.xyz, dir), dot(rec.row2.xyz, dir));
        let u = fract(atan2(local.z, local.x) / (2.0 * PI));
        let v = acos(clamp(local.y, -1.0, 1.0)) / PI;
        uv = vec2<f32>(u, v);
    } else if light_type < 2.5 {
        // Spot: perspective projection onto the outer cone (+Z forward).
        let p = vec4<f32>(world_pos, 1.0);
        let z = dot(rec.row2, p);
        if z <= 1e-5 {
            return vec3<f32>(0.0);
        }
        uv = vec2<f32>(dot(rec.row0, p) / z + 0.5, dot(rec.row1, p) / z + 0.5);
        if uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0 {
            return vec3<f32>(0.0);
        }
    } else if light_type < 3.5 {
        // Rect: mask across the emitting face [0, 1]^2.
        let p = vec4<f32>(world_pos, 1.0);
        uv = clamp(vec2<f32>(dot(rec.row0, p), dot(rec.row1, p)), vec2<f32>(0.0), vec2<f32>(1.0));
    } else {
        return vec3<f32>(1.0);
    }
    let atlas_uv = rec.uv_rect.xy + uv * rec.uv_rect.zw;
    let texel = textureSampleLevel(light_cookie_atlas, lighting_lookup_sampler, atlas_uv, 0.0);
    return texel.rgb * texel.a;
#else
    return vec3<f32>(1.0);
#endif
}

fn sample_light_ies(light: GpuLight3D, world_pos: vec3<f32>) -> f32 {
#ifdef HAS_COOKIES
    let slot = light.extra.z;
    if slot >= MAX_LIGHT_COOKIE_SLOTS {
        return 1.0;
    }
    let light_type = light.direction_type.w;
    if light_type < 0.5 || light_type > 2.5 {
        return 1.0;
    }
    let offset = world_pos - light.position_range.xyz;
    let len = length(offset);
    if len <= 1e-6 {
        return 1.0;
    }
    let rec = light_cookies.slots[slot];
    let dir = offset / len;
    let local = vec3<f32>(dot(rec.row0.xyz, dir), dot(rec.row1.xyz, dir), dot(rec.row2.xyz, dir));

    // PointLight3D: theta = 0 along local -Y (architectural nadir).
    // SpotLight3D: theta = 0 along local +Z (spot cone axis).
    var theta: f32;
    var phi: f32;
    if light_type < 1.5 {
        theta = acos(clamp(-local.y, -1.0, 1.0));
        phi = atan2(local.z, local.x);
    } else {
        theta = acos(clamp(local.z, -1.0, 1.0));
        phi = atan2(local.y, local.x);
    }
    if phi < 0.0 {
        phi = phi + 2.0 * PI;
    }

    let theta_min = rec.row0.w;
    let theta_max = rec.row1.w;
    if theta < theta_min || theta > theta_max {
        return 0.0;
    }
    let span = max(theta_max - theta_min, 1e-6);
    let u = clamp((theta - theta_min) / span, 0.0, 1.0);
    let v = clamp(phi / (2.0 * PI), 0.0, 1.0);
    let atlas_uv = rec.uv_rect.xy + vec2<f32>(u, v) * rec.uv_rect.zw;
    return textureSampleLevel(light_cookie_atlas, lighting_lookup_sampler, atlas_uv, 0.0).r;
#else
    return 1.0;
#endif
}
