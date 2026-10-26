// pbr/shading/area.wgsl - Light a rect or disc light reflects off a PBR
// surface, by linearly transformed cosines (Heitz et al. 2016, "Real-time
// polygonal-light shading with linearly transformed cosines"; discs after
// Heitz and Hill 2017). direct.wgsl sums it with the punctual lights.
//
// The table `just ltc-table` fits is lighting group 1's binding 18, its
// sampler 19. Both layers are indexed by (perceptual roughness,
// sqrt(1 - NoV)):
// - layer 0: M^-1 / M^-1[1][1], its elements (0,0), (0,2), (2,0), (2,2);
// - layer 1: the GGX albedo, its Schlick Fresnel part, 0, and in .w the
//   horizon-clipped form factor of a sphere cap over its unclipped one,
//   indexed instead by (cap centre's cosine to the normal * 0.5 + 0.5, form
//   factor).
//
// The specular lobes are isotropic GGX: anisotropy and sheen do not shape
// area-light highlights. direct.wgsl applies their shared map visibility.
#import "../brdf.wgsl"
#import "surface.wgsl"
#import "../diffusion_profile.wgsl"

@group(1) @binding(18) var ltc_table: texture_2d_array<f32>;
@group(1) @binding(19) var ltc_sampler: sampler;

const LTC_SIZE: f32 = 64.0;

// The light loop is non-uniform control flow, so every read names its level.
fn ltc_texel(uv: vec2<f32>, layer: i32) -> vec4<f32> {
    let centred = uv * ((LTC_SIZE - 1.0) / LTC_SIZE) + 0.5 / LTC_SIZE;
    return textureSampleLevel(ltc_table, ltc_sampler, centred, layer, 0.0);
}

// The horizon-clipped form factor of a shape whose vector form factor has
// length `form_factor` and `z` the cosine of its direction to the normal.
fn ltc_clipped(form_factor: f32, z: f32) -> f32 {
    return form_factor * ltc_texel(vec2<f32>(z * 0.5 + 0.5, form_factor), 1).w;
}

// The vector form factor of the arc from unit `a` to unit `b`: their cross
// product times theta / (2 pi sin theta), by Hill and Heitz's rational fit.
fn ltc_edge(a: vec3<f32>, b: vec3<f32>) -> vec3<f32> {
    let x = dot(a, b);
    let y = abs(x);
    let fit = (0.8543985 + (0.4965155 + 0.0145206 * y) * y)
        / (3.4175940 + (4.1616724 + y) * y);
    let theta_over_sin = select(0.5 * inverseSqrt(max(1.0 - x * x, 1e-7)) - fit, fit, x > 0.0);
    return cross(a, b) * theta_over_sin;
}

// The clipped form factor of the rect at `centre` with half extents
// `half_x` and `half_y` along its axes, seen through `m` from the shaded
// point. The corners wind so the sum points toward a rect that faces the
// point.
fn ltc_rect(m: mat3x3<f32>, centre: vec3<f32>, half_x: vec3<f32>, half_y: vec3<f32>) -> f32 {
    let p0 = normalize(m * (centre - half_x - half_y));
    let p1 = normalize(m * (centre - half_x + half_y));
    let p2 = normalize(m * (centre + half_x + half_y));
    let p3 = normalize(m * (centre + half_x - half_y));
    let sum = ltc_edge(p0, p1) + ltc_edge(p1, p2) + ltc_edge(p2, p3) + ltc_edge(p3, p0);
    let form_factor = length(sum);
    if (form_factor <= 0.0) {
        return 0.0;
    }
    return ltc_clipped(form_factor, sum.z / form_factor);
}

// The clipped form factor of the disc at `centre` with radii `radius_x` and
// `radius_y` along its axes, seen through `m` from the shaded point. Through
// `m` the disc is an ellipse and the directions to it an elliptic cone
// w^T Q w <= 0, whose vector form factor follows from Q's eigenvalues: two
// positive, e1 and e2, and one negative, e3, along the cone's axis.
fn ltc_disc(m: mat3x3<f32>, centre: vec3<f32>, radius_x: vec3<f32>, radius_y: vec3<f32>) -> f32 {
    let c = m * centre;
    let v1 = m * radius_x;
    let v2 = m * radius_y;
    // The ellipse's principal axes from the eigenvectors of the Gram matrix
    // of its conjugate radii v1 and v2.
    let d11 = dot(v1, v1);
    let d22 = dot(v2, v2);
    let d12 = dot(v1, v2);
    var axis1 = v1 * inverseSqrt(d11);
    var axis2 = v2 * inverseSqrt(d22);
    // The squared semi-axes along axis1 and axis2.
    var extent1 = d11;
    var extent2 = d22;
    if (abs(d12) > 1e-4 * sqrt(d11 * d22)) {
        let root_det = sqrt(max(d11 * d22 - d12 * d12, 0.0));
        let u = 0.5 * sqrt(max(d11 + d22 - 2.0 * root_det, 0.0));
        let v = 0.5 * sqrt(d11 + d22 + 2.0 * root_det);
        extent1 = (u + v) * (u + v);
        extent2 = (u - v) * (u - v);
        if (d11 > d22) {
            axis1 = normalize(d12 * v1 + (extent1 - d11) * v2);
            axis2 = normalize(d12 * v1 + (extent2 - d11) * v2);
        } else {
            axis1 = normalize(d12 * v2 + (extent1 - d22) * v1);
            axis2 = normalize(d12 * v2 + (extent2 - d22) * v1);
        }
    }
    var axis3 = cross(axis1, axis2);
    if (dot(axis3, c) < 0.0) {
        axis3 = -axis3;
    }
    // In (axis1, axis2, axis3) the ellipse lies in the plane at `l`, centred
    // on (x0, y0) * l: a (x - x0 z)^2 + b (y - y0 z)^2 - z^2 <= 0.
    let l = dot(axis3, c);
    if (l <= 0.0) {
        return 0.0;
    }
    let x0 = dot(axis1, c) / l;
    let y0 = dot(axis2, c) / l;
    let a = l * l / max(extent1, 1e-12);
    let b = l * l / max(extent2, 1e-12);
    let q00 = a;
    let q11 = b;
    let q22 = a * x0 * x0 + b * y0 * y0 - 1.0;
    let q02 = -a * x0;
    let q12 = -b * y0;
    // The largest eigenvalue by the trigonometric method, then the other two
    // from the trace and det(Q) = -a b without cancellation.
    let mean = (q00 + q11 + q22) / 3.0;
    let off = q02 * q02 + q12 * q12;
    let spread = sqrt(max(
        ((q00 - mean) * (q00 - mean) + (q11 - mean) * (q11 - mean)
            + (q22 - mean) * (q22 - mean) + 2.0 * off) / 6.0,
        1e-30,
    ));
    let b00 = (q00 - mean) / spread;
    let b11 = (q11 - mean) / spread;
    let b22 = (q22 - mean) / spread;
    let b02 = q02 / spread;
    let b12 = q12 / spread;
    let half_det = 0.5 * (b00 * (b11 * b22 - b12 * b12) - b02 * b02 * b11);
    let e1 = mean + 2.0 * spread * cos(acos(clamp(half_det, -1.0, 1.0)) / 3.0);
    let sum = 3.0 * mean - e1;
    let product = a * b / e1;
    let root = sqrt(sum * sum + 4.0 * product);
    var e2: f32;
    var e3: f32;
    if (sum >= 0.0) {
        e2 = 0.5 * (sum + root);
        e3 = -product / e2;
    } else {
        e3 = 0.5 * (sum - root);
        e2 = -product / e3;
    }
    let form_factor = -e3 * inverseSqrt((e1 - e3) * (e2 - e3));
    let direction = normalize(
        axis1 * (a * x0 / (a - e3)) + axis2 * (b * y0 / (b - e3)) + axis3,
    );
    return ltc_clipped(form_factor, direction.z);
}

// The tangent frame of `normal` with `view_dir` in its xz plane, which the
// table's lobes are fitted in: rows t1, t2 and the normal.
fn ltc_frame(normal: vec3<f32>, view_dir: vec3<f32>) -> mat3x3<f32> {
    let tangent = view_dir - normal * dot(view_dir, normal);
    var t1: vec3<f32>;
    if (dot(tangent, tangent) > 1e-8) {
        t1 = normalize(tangent);
    } else {
        // Seen along the normal the lobe is round: any tangent will do.
        let other = select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 0.0, 1.0), abs(normal.x) > 0.9);
        t1 = normalize(cross(normal, other));
    }
    return transpose(mat3x3<f32>(t1, cross(normal, t1), normal));
}

// The table's M^-1 at perceptual `roughness` and `n_dot_v`.
fn ltc_inverse(roughness: f32, n_dot_v: f32) -> mat3x3<f32> {
    let inverse = ltc_texel(vec2<f32>(roughness, sqrt(1.0 - n_dot_v)), 0);
    return mat3x3<f32>(
        vec3<f32>(inverse.x, 0.0, inverse.z),
        vec3<f32>(0.0, 1.0, 0.0),
        vec3<f32>(inverse.y, 0.0, inverse.w),
    );
}

// The GGX albedo and its Schlick Fresnel part at perceptual `roughness`.
fn ltc_albedo(roughness: f32, n_dot_v: f32) -> vec2<f32> {
    return ltc_texel(vec2<f32>(roughness, sqrt(1.0 - n_dot_v)), 1).xy;
}

// The clipped form factor of `light` seen from `world_pos` through `m`.
fn area_form_factor(light: GpuLight3D, world_pos: vec3<f32>, m: mat3x3<f32>) -> f32 {
    let half_x = light.shape.xyz;
    let half_y = cross(light.direction_type.xyz, normalize(half_x)) * light.shape.w;
    let centre = light.position_range.xyz - world_pos;
    if (light.direction_type.w < 3.5) {
        return ltc_rect(m, centre, half_x, half_y);
    }
    return ltc_disc(m, centre, half_x, half_y);
}

// The specular lobe's form factor and its F0 and F90 weights, for a GGX
// lobe of perceptual `roughness` about `normal`.
struct AreaLobe {
    form_factor: f32,
    albedo: vec2<f32>,
};

fn area_lobe(
    light: GpuLight3D,
    world_pos: vec3<f32>,
    normal: vec3<f32>,
    view_dir: vec3<f32>,
    roughness: f32,
) -> AreaLobe {
    let n_dot_v = clamp(dot(normal, view_dir), 1e-4, 1.0);
    let m = ltc_inverse(roughness, n_dot_v) * ltc_frame(normal, view_dir);
    return AreaLobe(area_form_factor(light, world_pos, m), ltc_albedo(roughness, n_dot_v));
}

// How much of an area light reaches `distance` from its centre: all of it
// near, fading to nothing at its `range` as punctual lights do, so the
// clusters, which list it only within its range, cut nothing visible.
fn area_range_window(distance: f32, range: f32) -> f32 {
    if (range <= 0.0) {
        return 1.0;
    }
    let ratio = distance / range;
    let ratio2 = ratio * ratio;
    let falloff = saturate(1.0 - ratio2 * ratio2);
    return falloff * falloff;
}

// Diffuse-weighted entry transmission over the contributing back hemisphere.
// LTC still owns geometry/form factor. This bounded GL4 ratio is an angular
// approximation, not a replacement form-factor or specular integrator.
const THIN_AREA_NODES = array<f32, 4>(-0.8611363, -0.33998105, 0.33998105, 0.8611363);
const THIN_AREA_WEIGHTS = array<f32, 4>(0.34785485, 0.65214515, 0.65214515, 0.34785485);

fn thin_area_sample(point: vec3<f32>, back: vec3<f32>, emitter: vec3<f32>, ior: f32) -> vec2<f32> {
    let r2 = dot(point, point);
    if r2 <= 1e-12 { return vec2<f32>(0.0); }
    let direction = point * inverseSqrt(r2);
    let cosine = max(dot(back, direction), 0.0);
    let weight = cosine * max(-dot(emitter, direction), 0.0) / r2;
    return vec2<f32>(weight * thin_interface(cosine, ior), weight);
}

fn thin_rect_strip(centre: vec3<f32>, x: vec3<f32>, y: vec3<f32>,
    back: vec3<f32>, emitter: vec3<f32>, ior: f32, limits: vec2<f32>) -> vec2<f32> {
    let cz = dot(back, centre);
    let dx = dot(back, x);
    let dy = dot(back, y);
    let half_v = (limits.y - limits.x) * 0.5;
    let mid_v = (limits.y + limits.x) * 0.5;
    var integral = vec2<f32>(0.0);
    for (var j = 0u; j < 4u; j += 1u) {
        let v = mid_v + half_v * THIN_AREA_NODES[j];
        var lower = -1.0;
        if dx > 0.0 { lower = max(lower, (-cz - dy * v) / dx); }
        let half_u = max(1.0 - lower, 0.0) * 0.5;
        for (var i = 0u; i < 4u; i += 1u) {
            let u = 1.0 - half_u + half_u * THIN_AREA_NODES[i];
            integral += thin_area_sample(centre + x * u + y * v, back, emitter, ior)
                * (THIN_AREA_WEIGHTS[i] * THIN_AREA_WEIGHTS[j] * half_u * half_v);
        }
    }
    return integral;
}

fn thin_rect_entry(centre: vec3<f32>, half_x: vec3<f32>, half_y: vec3<f32>,
    back: vec3<f32>, emitter: vec3<f32>, ior: f32) -> f32 {
    var x = half_x;
    var y = half_y;
    if abs(dot(back, y)) > abs(dot(back, x)) { x = half_y; y = half_x; }
    if dot(back, x) < 0.0 { x = -x; }
    let cz = dot(back, centre);
    let dx = dot(back, x);
    let dy = dot(back, y);
    var limits = vec2<f32>(-1.0, 1.0);
    if dy > 0.0 { limits.x = max(limits.x, (-cz - dx) / dy); }
    if dy < 0.0 { limits.y = min(limits.y, (-cz - dx) / dy); }
    if limits.x >= limits.y || (dx == 0.0 && cz <= 0.0) { return 0.0; }
    var split = limits.y;
    if dy != 0.0 { split = clamp((dx - cz) / dy, limits.x, limits.y); }
    var integral = thin_rect_strip(centre, x, y, back, emitter, ior, vec2<f32>(limits.x, split));
    if split < limits.y {
        integral += thin_rect_strip(centre, x, y, back, emitter, ior, vec2<f32>(split, limits.y));
    }
    if integral.y <= 0.0 { return 0.0; }
    return clamp(integral.x / integral.y, 0.0, 1.0);
}

fn thin_disc_entry(centre: vec3<f32>, half_x: vec3<f32>, half_y: vec3<f32>,
    back: vec3<f32>, emitter: vec3<f32>, ior: f32) -> f32 {
    let dx = dot(back, half_x);
    let dy = dot(back, half_y);
    let gradient = length(vec2<f32>(dx, dy));
    var x = half_x;
    var y = half_y;
    var lower = -1.0;
    let cz = dot(back, centre);
    if gradient > 0.0 {
        x = (half_x * dx + half_y * dy) / gradient;
        y = (-half_x * dy + half_y * dx) / gradient;
        lower = max(lower, -cz / gradient);
    } else if cz <= 0.0 { return 0.0; }
    if lower >= 1.0 { return 0.0; }
    // u=cos(theta), v=sin(theta)*s removes the clipped-disc endpoint
    // square-root singularity. Its area Jacobian is sin(theta)^2.
    let angle = acos(lower);
    var integral = vec2<f32>(0.0);
    for (var i = 0u; i < 4u; i += 1u) {
        let theta = angle * (THIN_AREA_NODES[i] + 1.0) * 0.5;
        let u = cos(theta);
        let radius = sin(theta);
        for (var j = 0u; j < 4u; j += 1u) {
            let v = radius * THIN_AREA_NODES[j];
            integral += thin_area_sample(centre + x * u + y * v, back, emitter, ior)
                * (THIN_AREA_WEIGHTS[i] * THIN_AREA_WEIGHTS[j] * angle * 0.5 * radius * radius);
        }
    }
    if integral.y <= 0.0 { return 0.0; }
    return clamp(integral.x / integral.y, 0.0, 1.0);
}

fn thin_area_entry(light: GpuLight3D, world_pos: vec3<f32>, normal: vec3<f32>, ior: f32) -> f32 {
    if ior <= 1.0 { return 1.0; }
    let x = light.shape.xyz;
    let y = cross(light.direction_type.xyz, normalize(x)) * light.shape.w;
    let centre = light.position_range.xyz - world_pos;
    if light.direction_type.w < 3.5 {
        return thin_rect_entry(centre, x, y, -normal, light.direction_type.xyz, ior);
    }
    return thin_disc_entry(centre, x, y, -normal, light.direction_type.xyz, ior);
}

// Radiance the rect or disc `light` reflects off `surface` at `world_pos`
// toward `view_dir`.
fn shade_area_light(
    surface: PbrSurface,
    light: GpuLight3D,
    world_pos: vec3<f32>,
    view_dir: vec3<f32>,
    profile: DiffusionProfile,
) -> PbrLighting {
    // A one-sided emitter lights only what lies in front of it.
    if (dot(world_pos - light.position_range.xyz, light.direction_type.xyz) <= 0.0) {
        return no_pbr_lighting();
    }
    let window = area_range_window(
        distance(world_pos, light.position_range.xyz),
        light.position_range.w,
    );
    if (window <= 0.0) {
        return no_pbr_lighting();
    }
    let luminance = light.color_intensity.xyz * light.color_intensity.w * window;
    let normal = surface.normal;
    let n_dot_v = clamp(dot(normal, view_dir), 1e-4, 1.0);
    let f0 = surface_f0(surface);
    let f90 = surface_f90(surface);

    let lobe = area_lobe(light, world_pos, normal, view_dir, surface.roughness);
    let specular = (f0 * (lobe.albedo.x - lobe.albedo.y) + vec3<f32>(f90) * lobe.albedo.y)
        * lobe.form_factor;
    let kd = (vec3<f32>(1.0) - fresnel_schlick_color_f90(n_dot_v, f0, f90))
        * (1.0 - surface.metallic) * (1.0 - surface.transmission);
    let diffuse = kd
        * area_form_factor(light, world_pos, ltc_frame(surface_diffuse_normal(surface), view_dir));
    var transmitted = vec3<f32>(0.0);
    let thin_mask = surface_subsurface_mask(surface) * (1.0 - surface.metallic);
    if thin_mask > 0.0 {
        let back_form = area_form_factor(light, world_pos, ltc_frame(-normal, view_dir));
        if back_form > 0.0 {
            transmitted = thin_transmittance(profile, surface.thickness,
                thin_area_entry(light, world_pos, normal, profile.transmission.w),
                max(dot(normal, view_dir), 0.0))
                * (thin_mask * back_form) * luminance;
        }
    }
    var base = PbrLighting(diffuse * luminance, specular * luminance, transmitted);
    if surface.model == SHADING_MODEL_HAIR {
        base = PbrLighting(vec3<f32>(0.0), pbr_radiance(surface, base), vec3<f32>(0.0));
    }
    if (surface.clearcoat <= 0.0) {
        return base;
    }

    // Clearcoat: a GGX lobe of the coat's roughness about its own normal,
    // F0 0.04, over the base dimmed by the coat's Fresnel at the view.
    let coat_normal = surface.clearcoat_normal;
    let coat_n_dot_v = clamp(dot(coat_normal, view_dir), 1e-4, 1.0);
    let coat_roughness = max(surface.clearcoat_roughness, 0.04);
    let coat_lobe = area_lobe(light, world_pos, coat_normal, view_dir, coat_roughness);
    let coat = surface.clearcoat * (0.04 * (coat_lobe.albedo.x - coat_lobe.albedo.y)
        + coat_lobe.albedo.y) * coat_lobe.form_factor * luminance;
    let fcc = fresnel_schlick_f90(coat_n_dot_v, 0.04, 1.0) * surface.clearcoat;
    base = scale_pbr_lighting(base, 1.0 - fcc);
    base.specular = base.specular + coat;
    return base;
}
