// One gather and composite. Sharp radiance is never sampled at a neighbour.
#import "../common/constants.wgsl"
#import "../common/gbuffer_header.wgsl"
#import "../common/gbuffer_codec.wgsl"
#import "../common/screen_uv.wgsl"
#import "../public/render/camera.wgsl"
#import "../fullscreen.wgsl"
#import "diffusion_profile.wgsl"

@group(0) @binding(0) var<uniform> camera: AcaciaCameraUniforms;
#ifdef MULTISAMPLED
@group(1) @binding(0) var sharp_texture: texture_multisampled_2d<f32>;
@group(1) @binding(1) var center_texture: texture_multisampled_2d<f32>;
#else
@group(1) @binding(0) var sharp_texture: texture_2d<f32>;
@group(1) @binding(1) var center_texture: texture_2d<f32>;
#endif
@group(1) @binding(2) var irradiance_texture: texture_2d<f32>;
@group(1) @binding(3) var albedo_texture: texture_2d<u32>;
@group(1) @binding(4) var normal_texture: texture_2d<u32>;
@group(1) @binding(5) var model_texture: texture_2d<u32>;
@group(1) @binding(6) var depth_texture: texture_depth_2d;
@group(1) @binding(7) var<uniform> profiles: array<DiffusionProfile, 16>;

// Positive Gaussian quadrature of the existing truncated Burley radial measure.
// radius/d, weight/4. Each ring has four antipodal directions.
const DISC_RINGS: array<vec2<f32>, 3> = array<vec2<f32>, 3>(
    vec2<f32>(0.845289648, 0.168419167),
    vec2<f32>(5.04910803, 0.0738075301),
    vec2<f32>(12.4963779, 0.00777329784),
);
// Static 4x4 receiver phases. Jitter adds rotation only for temporal outputs.
const DISC_PHASES: array<vec2<f32>, 48> = array<vec2<f32>, 48>(
    vec2<f32>(0.99879545, 0.0490676761),
    vec2<f32>(0.989176512, 0.146730468),
    vec2<f32>(0.970031261, 0.242980182),
    vec2<f32>(0.941544056, 0.336889863),
    vec2<f32>(0.903989315, 0.427555084),
    vec2<f32>(0.857728601, 0.514102757),
    vec2<f32>(0.803207517, 0.59569931),
    vec2<f32>(0.740951121, 0.671558976),
    vec2<f32>(0.671558976, 0.740951121),
    vec2<f32>(0.59569931, 0.803207517),
    vec2<f32>(0.514102757, 0.857728601),
    vec2<f32>(0.427555084, 0.903989315),
    vec2<f32>(0.336889863, 0.941544056),
    vec2<f32>(0.242980182, 0.970031261),
    vec2<f32>(0.146730468, 0.989176512),
    vec2<f32>(0.0490676761, 0.99879545),
    vec2<f32>(0.638495684, 0.769625425),
    vec2<f32>(0.559984624, 0.828503013),
    vec2<f32>(0.476080686, 0.879401624),
    vec2<f32>(0.387591779, 0.921831131),
    vec2<f32>(0.295370162, 0.955382884),
    vec2<f32>(0.200303987, 0.979733825),
    vec2<f32>(0.103308767, 0.994649351),
    vec2<f32>(0.00531862071, 0.999985874),
    vec2<f32>(-0.0927227437, 0.995691955),
    vec2<f32>(-0.189871132, 0.98180902),
    vec2<f32>(-0.28519097, 0.958470702),
    vec2<f32>(-0.377764255, 0.92590183),
    vec2<f32>(-0.466699451, 0.884415984),
    vec2<f32>(-0.55114013, 0.834412694),
    vec2<f32>(-0.630272985, 0.776373625),
    vec2<f32>(-0.703335941, 0.71085763),
    vec2<f32>(0.99068135, 0.136200219),
    vec2<f32>(0.972561002, 0.232648119),
    vec2<f32>(0.94507432, 0.32685551),
    vec2<f32>(0.908486068, 0.417915076),
    vec2<f32>(0.86314863, 0.504949927),
    vec2<f32>(0.809498608, 0.587121785),
    vec2<f32>(0.748052657, 0.663639426),
    vec2<f32>(0.67940253, 0.733765781),
    vec2<f32>(0.604209423, 0.796825588),
    vec2<f32>(0.523197412, 0.852211535),
    vec2<f32>(0.437146723, 0.899390221),
    vec2<f32>(0.346886069, 0.937907279),
    vec2<f32>(0.253284752, 0.967391789),
    vec2<f32>(0.157244131, 0.987559736),
    vec2<f32>(0.0596891753, 0.998216987),
    vec2<f32>(-0.0384406187, 0.999260902),
);
const DISC_MIN_NORMAL: f32 = 1.17549435e-38;

struct DiscFrame {
    pixel: vec2<i32>,
    uv: vec2<f32>,
    step_x: vec2<f32>,
    step_y: vec2<f32>,
    inverse_uv: mat2x2<f32>,
    size: vec2<i32>,
    world: vec3<f32>,
    clip: vec4<f32>,
    tangent: vec3<f32>,
    bitangent: vec3<f32>,
    plane_normal: vec3<f32>,
    surface_normal: vec3<f32>,
    resolved_center: vec4<f32>,
    center_coverage: f32,
    plane_limit: f32,
    profile: u32,
    valid: bool,
};
struct DiscAddress {
    pixel: vec2<i32>,
    uv: vec2<f32>,
    valid: bool,
};

// Unit weights need no reciprocal; every other denominator keeps the same divide.
fn disc_normalize(value: f32, weight: f32) -> f32 {
    if weight == 1.0 { return value; }
    return value / weight;
}

fn disc_finite(value: vec4<f32>) -> bool {
    return all(abs(value) <= vec4<f32>(FLT_MAX));
}

fn disc_inside(pixel: vec2<i32>, uv: vec2<f32>, size: vec2<i32>) -> bool {
    return all(pixel >= vec2<i32>(0)) && all(pixel < size)
        && all(uv >= vec2<f32>(0.0)) && all(uv < vec2<f32>(1.0));
}

fn disc_world(pixel: vec2<i32>, uv: vec2<f32>, size: vec2<i32>) -> vec4<f32> {
    if !disc_inside(pixel, uv, size) { return vec4<f32>(0.0); }
    let depth = textureLoad(depth_texture, pixel, 0);
    if !(depth >= 0.0 && depth < 1.0) { return vec4<f32>(0.0); }
    let h = camera.inv_view_proj * vec4<f32>(uv_to_ndc(uv), depth, 1.0);
    if !disc_finite(h) || abs(h.w) < DISC_MIN_NORMAL { return vec4<f32>(0.0); }
    let point = h.xyz / h.w;
    if !disc_finite(vec4<f32>(point, 1.0)) { return vec4<f32>(0.0); }
    return vec4<f32>(point, 1.0);
}

fn disc_axis(frame: DiscFrame, axis: vec2<i32>, uv_step: vec2<f32>) -> vec4<f32> {
    var best = vec4<f32>(0.0);
    var shortest = FLT_MAX;
    for (var side = 0u; side < 2u; side++) {
        let sign: i32 = select(-1, 1, side == 0u);
        let point = disc_world(frame.pixel + axis * sign,
            frame.uv + uv_step * f32(sign), frame.size);
        if point.w == 0.0 { continue; }
        let delta = (point.xyz - frame.world) * f32(sign);
        let squared = dot(delta, delta);
        if squared >= DISC_MIN_NORMAL && squared < shortest && disc_finite(vec4<f32>(delta, squared)) {
            shortest = squared;
            best = vec4<f32>(delta, 1.0);
        }
    }
    return best;
}

fn disc_frame(pixel: vec2<i32>, uv: vec2<f32>, step_x: vec2<f32>, step_y: vec2<f32>,
    profile: u32, distance: f32) -> DiscFrame {
    var frame: DiscFrame;
    frame.pixel = pixel;
    frame.uv = uv;
    frame.step_x = step_x;
    frame.step_y = step_y;
    frame.size = vec2<i32>(textureDimensions(irradiance_texture));
    frame.profile = profile;
    let determinant = step_x.x * step_y.y - step_x.y * step_y.x;
    if !(abs(determinant) >= DISC_MIN_NORMAL && abs(determinant) <= FLT_MAX) { return frame; }
    frame.inverse_uv = mat2x2<f32>(vec2<f32>(step_y.y, -step_x.y),
        vec2<f32>(-step_y.x, step_x.x)) * (1.0 / determinant);
    let point = disc_world(pixel, uv, frame.size);
    if point.w == 0.0 { return frame; }
    frame.world = point.xyz;
    frame.clip = camera.view_proj * vec4<f32>(point.xyz, 1.0);
    if !disc_finite(frame.clip) || frame.clip.w <= 0.0 { return frame; }
    let dx = disc_axis(frame, vec2<i32>(1, 0), step_x);
    let dy = disc_axis(frame, vec2<i32>(0, 1), step_y);
    let perpendicular = cross(dx.xyz, dy.xyz);
    let plane_squared = dot(perpendicular, perpendicular);
    if dx.w == 0.0 || dy.w == 0.0
        || !(plane_squared >= DISC_MIN_NORMAL && plane_squared <= FLT_MAX) {
        return frame;
    }
    frame.tangent = normalize(dx.xyz);
    frame.plane_normal = normalize(perpendicular);
    frame.bitangent = normalize(cross(frame.plane_normal, frame.tangent));
    frame.surface_normal = gbuffer_normal(textureLoad(normal_texture, pixel, 0));
    if !disc_finite(vec4<f32>(frame.surface_normal, 1.0))
        || dot(frame.surface_normal, frame.surface_normal) <= 0.0 { return frame; }
    let footprint = max(length(dx.xyz), length(dy.xyz));
    frame.plane_limit = max(2.0 * footprint, 3.0 * distance);
    frame.valid = disc_finite(vec4<f32>(frame.plane_normal, frame.plane_limit))
        && disc_finite(vec4<f32>(frame.tangent, 1.0))
        && disc_finite(vec4<f32>(frame.bitangent, 1.0));
    if frame.valid {
        frame.resolved_center = textureLoad(irradiance_texture, pixel, 0);
        frame.center_coverage = disc_coverage(pixel);
    }
    return frame;
}

fn disc_address(frame: DiscFrame, displacement: vec3<f32>) -> DiscAddress {
    var address: DiscAddress;
    let v = camera.view_proj * vec4<f32>(displacement, 0.0);
    let end_w = frame.clip.w + v.w;
    let denominator = frame.clip.w * end_w;
    if end_w <= 0.0 || denominator < DISC_MIN_NORMAL || denominator > FLT_MAX {
        return address;
    }
    // Each physical sign is projected separately; perspective offsets need
    // not be antisymmetric when the tangent displacement changes clip w.
    let delta_ndc = (v.xy * frame.clip.w - frame.clip.xy * v.w) / denominator;
    let delta_uv = ndc_to_uv(delta_ndc) - ndc_to_uv(vec2<f32>(0.0));
    let pixels = frame.inverse_uv * delta_uv;
    if !disc_finite(vec4<f32>(pixels, 0.0, 1.0))
        || any(abs(pixels) > vec2<f32>(frame.size)) { return address; }
    let offset = vec2<i32>(round(pixels));
    address.pixel = frame.pixel + offset;
    address.uv = frame.uv + frame.step_x * f32(offset.x) + frame.step_y * f32(offset.y);
    address.valid = disc_inside(address.pixel, address.uv, frame.size);
    return address;
}

fn disc_coverage(pixel: vec2<i32>) -> f32 {
#ifdef MULTISAMPLED
    let count = textureNumSamples(center_texture);
    var covered = 0u;
    for (var sample = 0u; sample < count; sample++) {
        covered += select(0u, 1u, textureLoad(center_texture, pixel, i32(sample)).a > 0.0);
    }
    return f32(covered) / f32(count);
#else
    return 1.0;
#endif
}

fn disc_direction(base: vec2<f32>, angular: u32) -> vec2<f32> {
    switch angular {
        case 1u: { return vec2<f32>(-base.y, base.x); }
        case 2u: { return -base; }
        case 3u: { return vec2<f32>(base.y, -base.x); }
        default: { return base; }
    }
}

fn disc_diffuse(frame: DiscFrame, distance: vec3<f32>, support: vec3<f32>,
    rotation: vec2<f32>, center: vec3<f32>) -> vec3<f32> {
    // Each channel retains its own radii, addresses and normalization. Only
    // the common ring rotation and angular direction are evaluated once.
    var eligible = vec3<bool>(false);
    var center_valid = vec3<bool>(false);
    var center_incident = vec3<f32>(0.0);
    let source_center = frame.resolved_center;
    for (var channel = 0u; channel < 3u; channel++) {
        eligible[channel] = distance[channel] > 0.0 && support[channel] > 0.0
            && support[channel] <= FLT_MAX;
        if !eligible[channel] { continue; }
        center_valid[channel] = source_center.a > 0.0 && frame.center_coverage > 0.0
            && source_center[channel] >= 0.0 && source_center[channel] <= FLT_MAX;
        if center_valid[channel] && source_center[channel] > 0.0 {
            center_incident[channel] = disc_normalize(source_center[channel], source_center.a);
            center_valid[channel] = center_incident[channel] > 0.0
                && center_incident[channel] <= FLT_MAX;
        }
    }
    let phase_cell = (u32(frame.pixel.x) & 3u) + 4u * (u32(frame.pixel.y) & 3u);
    var weighted = vec3<f32>(0.0);
    var weight_sum = vec3<f32>(0.0);
    var touched_neighbor = vec3<bool>(false);
    for (var ring_index = 0u; ring_index < 3u; ring_index++) {
        let ring = DISC_RINGS[ring_index];
        var radius = vec3<f32>(0.0);
        var ring_active = vec3<bool>(false);
        for (var channel = 0u; channel < 3u; channel++) {
            if !eligible[channel] { continue; }
            radius[channel] = ring.x * distance[channel];
            ring_active[channel] = !(radius[channel] > support[channel]);
        }
        if !any(ring_active) { continue; }
        let phase = DISC_PHASES[ring_index * 16u + ((phase_cell + 5u * ring_index) & 15u)];
        let base_direction = vec2<f32>(phase.x * rotation.x - phase.y * rotation.y,
            phase.x * rotation.y + phase.y * rotation.x);
        var angular_sum = vec3<f32>(0.0);
        var angular_coverage = vec3<f32>(0.0);
        for (var angular = 0u; angular < 4u; angular++) {
            let direction = disc_direction(base_direction, angular);
            for (var channel = 0u; channel < 3u; channel++) {
                if !ring_active[channel] { continue; }
                let displacement = (frame.tangent * direction.x + frame.bitangent * direction.y) * radius[channel];
                let address = disc_address(frame, displacement);
                if !address.valid { continue; }
                if all(address.pixel == frame.pixel) {
                    if !center_valid[channel] { continue; }
                    if center_incident[channel] > 0.0 {
                        angular_sum[channel] += frame.center_coverage * center_incident[channel];
                    }
                    angular_coverage[channel] += frame.center_coverage;
                    continue;
                }
                let header = textureLoad(model_texture, address.pixel, 0).r;
                if !gbuffer_has_subsurface_payload(header)
                    || gbuffer_header_profile(header) != frame.profile { continue; }
                let source = textureLoad(irradiance_texture, address.pixel, 0);
                if !(source.a > 0.0) { continue; }
                let point = disc_world(address.pixel, address.uv, frame.size);
                if point.w == 0.0
                    || abs(dot(point.xyz - frame.world, frame.plane_normal)) > frame.plane_limit { continue; }
                let normal = gbuffer_normal(textureLoad(normal_texture, address.pixel, 0));
                if !disc_finite(vec4<f32>(normal, 1.0))
                    || !(dot(normal, frame.surface_normal) > 0.0) { continue; }
                // Coverage is geometric sample area, not the material mask.
                let coverage = disc_coverage(address.pixel);
                if coverage <= 0.0 { continue; }
                let source_channel = source[channel];
                if !(source_channel >= 0.0 && source_channel <= FLT_MAX) { continue; }
                if source_channel > 0.0 {
                    let incident = disc_normalize(source_channel, source.a);
                    if !(incident > 0.0 && incident <= FLT_MAX) { continue; }
                    angular_sum[channel] += coverage * incident;
                }
                // Zero irradiance still occupies geometric area in the kernel.
                angular_coverage[channel] += coverage;
                touched_neighbor[channel] = touched_neighbor[channel] || any(address.pixel != frame.pixel);
            }
        }
        // For each channel this is the same ring/angular accumulation order.
        let weight = ring.y;
        for (var channel = 0u; channel < 3u; channel++) {
            if !ring_active[channel] { continue; }
            if angular_sum[channel] > 0.0 { weighted[channel] += weight * angular_sum[channel]; }
            weight_sum[channel] += weight * angular_coverage[channel];
        }
    }
    var result = center;
    for (var channel = 0u; channel < 3u; channel++) {
        // Preserve the per-sample centre when no real neighbour participates.
        if !eligible[channel] || !touched_neighbor[channel]
            || !(weight_sum[channel] >= DISC_MIN_NORMAL && weight_sum[channel] <= FLT_MAX)
            || !(weighted[channel] >= 0.0 && weighted[channel] <= FLT_MAX) { continue; }
        if weighted[channel] == 0.0 {
            result[channel] = 0.0;
        } else {
            result[channel] = disc_normalize(weighted[channel], weight_sum[channel]);
        }
    }
    return result;
}

fn gather_diffuse(pixel: vec2<i32>, uv: vec2<f32>, step_x: vec2<f32>, step_y: vec2<f32>,
    center: vec4<f32>) -> vec3<f32> {
    let unfiltered = vec3<f32>(disc_normalize(center.r, center.a),
        disc_normalize(center.g, center.a), disc_normalize(center.b, center.a));
    let header = textureLoad(model_texture, pixel, 0).r;
    if !gbuffer_has_subsurface_payload(header) { return unfiltered; }
    let profile = gbuffer_header_profile(header);
    if profile >= 16u { return unfiltered; }
    let scatter = profiles[profile].scatter;
    let distance = max(scatter.x, max(scatter.y, scatter.z));
    if !(distance > 0.0 && scatter.w > 0.0) || !disc_finite(scatter) { return unfiltered; }
    let frame = disc_frame(pixel, uv, step_x, step_y, profile, distance);
    if !frame.valid { return unfiltered; }
    // Jitter varies only when this output actually accumulates temporally.
    // Static non-TAA views/captures use the exact same fixed ring pattern.
    var rotation = vec2<f32>(1.0, 0.0);
    if any(camera.jitter != vec2<f32>(0.0)) {
        let jitter_uv = ndc_to_uv(camera.jitter) - ndc_to_uv(vec2<f32>(0.0));
        let angle = TWO_PI * fract(dot(frame.inverse_uv * jitter_uv,
            vec2<f32>(0.754877666, 0.569840296)));
        rotation = vec2<f32>(cos(angle), sin(angle));
    }
    var support = vec3<f32>(0.0);
    for (var channel = 0u; channel < 3u; channel++) {
        support[channel] = scatter.w * (scatter[channel] / distance);
    }
    return disc_diffuse(frame, scatter.rgb, support, rotation, unfiltered);
}

@fragment
fn fs_main(in: FullscreenOutput,
#ifdef MULTISAMPLED
    @builtin(sample_index) sample: u32,
#endif
) -> @location(0) vec4<f32> {
    // Derivatives must be evaluated before any per-pixel eligibility branch.
    // They map view-local UV to texels even inside a partial output viewport.
    let step_x = dpdx(in.uv);
    let step_y = dpdy(in.uv);
    let pixel = vec2<i32>(in.position.xy);
#ifdef MULTISAMPLED
    let sharp = textureLoad(sharp_texture, pixel, i32(sample));
    let center = textureLoad(center_texture, pixel, i32(sample));
#else
    let sharp = textureLoad(sharp_texture, pixel, 0);
    let center = textureLoad(center_texture, pixel, 0);
#endif
    // Includes uncovered samples and profile0/Hair/metal/iris. This preserves
    // the source colour and alpha in DontClear and partial camera outputs.
    if center.a == 0.0 { return sharp; }
    let albedo = gbuffer_albedo(textureLoad(albedo_texture, pixel, 0)).rgb;
    let diffuse = gather_diffuse(pixel, in.uv, step_x, step_y, center);
    var radiance = sharp.rgb;
    for (var channel = 0u; channel < 3u; channel++) {
        if albedo[channel] > 0.0 && diffuse[channel] > 0.0 {
            radiance[channel] += diffuse[channel] * albedo[channel] * center.a;
        }
    }
    return vec4<f32>(min(radiance, vec3<f32>(HALF_MAX)), sharp.a);
}
