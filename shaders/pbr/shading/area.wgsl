// pbr/shading/area.wgsl - Light a rect or disc light reflects off a PBR
// surface, by linearly transformed cosines (Heitz et al. 2016, "Real-time
// polygonal-light shading with linearly transformed cosines"; discs after
// Heitz and Hill 2017). direct.wgsl sums it with the punctual lights.
//
// The table `just generate ltc-table` fits is lighting group 1's binding 18, its
// sampler 19, shared with the BRDF layer. Both LTC layers are indexed by (perceptual roughness,
// sqrt(1 - NoV)):
// - layer 1: M^-1 / M^-1[1][1], its elements (0,0), (0,2), (2,0), (2,2);
// - layer 2: the GGX albedo, its Schlick Fresnel part, 0, and in .w the
//   horizon-clipped form factor of a sphere cap over its unclipped one,
//   indexed instead by (cap centre's cosine to the normal * 0.5 + 0.5, form
//   factor).
//
// The specular lobes are isotropic GGX: anisotropy and sheen do not shape
// area-light highlights. direct.wgsl applies their shared map visibility.
#import "../brdf.wgsl"
#import "surface.wgsl"
#import "../diffusion_profile.wgsl"
#import "lookup.wgsl"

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
    if (x > 0.0) {
        return cross(a, b) * fit;
    }
    let theta_over_sin = 0.5 * inverseSqrt(max(1.0 - x * x, 1e-7)) - fit;
    return cross(a, b) * theta_over_sin;
}

// The clipped form factor of ordered corner rays, projected onto normal.
// The same vector integral works in world space for diffuse and in the
// transformed lobe's coordinates for specular and coat.
fn ltc_rect(corners: mat4x3<f32>, normal: vec3<f32>) -> f32 {
    let heights = vec4<f32>(
        dot(corners[0], normal),
        dot(corners[1], normal),
        dot(corners[2], normal),
        dot(corners[3], normal),
    );
    if (all(heights <= vec4<f32>(0.0))) {
        return 0.0;
    }
    let p0 = normalize(corners[0]);
    let p1 = normalize(corners[1]);
    let p2 = normalize(corners[2]);
    let p3 = normalize(corners[3]);
    let sum = ltc_edge(p0, p1) + ltc_edge(p1, p2) + ltc_edge(p2, p3) + ltc_edge(p3, p0);
    if (all(heights >= vec4<f32>(0.0))) {
        return max(dot(sum, normal), 0.0);
    }
    let form_factor = length(sum);
    if (form_factor <= 0.0) {
        return 0.0;
    }
    return ltc_clipped(form_factor, dot(sum, normal) / form_factor);
}

// The clipped form factor of an ellipse with centre c and conjugate
// radii v1 and v2, projected onto normal. Its directions form an elliptic
// cone whose vector form factor follows from its quadratic eigenvalues.
fn ltc_disc(c: vec3<f32>, v1: vec3<f32>, v2: vec3<f32>, normal: vec3<f32>) -> f32 {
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
    return ltc_clipped(form_factor, dot(direction, normal));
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

// Material and view terms shared by every accepted area light at this pixel.
struct AreaSurface {
    specular_transform: mat3x3<f32>,
    diffuse_normal: vec3<f32>,
    specular_weight: vec3<f32>,
    diffuse_weight: vec3<f32>,
    coat_transform: mat3x3<f32>,
    coat_weight: f32,
    coat_transmission: f32,
};

fn prepare_area_surface(surface: PbrSurface, view_dir: vec3<f32>) -> AreaSurface {
    let normal = surface.normal;
    let n_dot_v = clamp(dot(normal, view_dir), 1e-4, 1.0);
    let f0 = surface_f0(surface);
    let f90 = surface_f90(surface);
    let albedo = ltc_albedo(surface.roughness, n_dot_v);
    var prepared: AreaSurface;
    prepared.specular_transform = ltc_inverse(surface.roughness, n_dot_v)
        * ltc_frame(normal, view_dir);
    prepared.diffuse_normal = surface_diffuse_normal(surface);
    prepared.specular_weight = f0 * (albedo.x - albedo.y) + vec3<f32>(f90) * albedo.y;
    prepared.diffuse_weight = (vec3<f32>(1.0) - fresnel_schlick_color_f90(n_dot_v, f0, f90))
        * (1.0 - surface.metallic) * (1.0 - surface.transmission);
    prepared.coat_transmission = 1.0;
    if (!(surface.clearcoat <= 0.0)) {
        let coat_normal = surface.clearcoat_normal;
        let coat_n_dot_v = clamp(dot(coat_normal, view_dir), 1e-4, 1.0);
        let coat_roughness = max(surface.clearcoat_roughness, 0.04);
        let coat_albedo = ltc_albedo(coat_roughness, coat_n_dot_v);
        prepared.coat_transform = ltc_inverse(coat_roughness, coat_n_dot_v)
            * ltc_frame(coat_normal, view_dir);
        prepared.coat_weight = surface.clearcoat
            * (0.04 * (coat_albedo.x - coat_albedo.y) + coat_albedo.y);
        prepared.coat_transmission = 1.0
            - fresnel_schlick_f90(coat_n_dot_v, 0.04, 1.0) * surface.clearcoat;
    }
    return prepared;
}

// Only the fitted specular lobes need a coordinate transform. Diffuse's
// orthonormal tangent frame would leave this vector integral unchanged.
fn area_form_factors(
    light_kind: f32,
    centre: vec3<f32>,
    half_x: vec3<f32>,
    half_y: vec3<f32>,
    prepared: ptr<function, AreaSurface>,
    has_coat: bool,
) -> vec3<f32> {
    let normal = vec3<f32>(0.0, 0.0, 1.0);
    var factors: vec3<f32>;
    if (light_kind < 3.5) {
        let corners = mat4x3<f32>(
            centre - half_x - half_y,
            centre - half_x + half_y,
            centre + half_x + half_y,
            centre + half_x - half_y,
        );
        factors.x = ltc_rect((*prepared).specular_transform * corners, normal);
        factors.y = ltc_rect(corners, (*prepared).diffuse_normal);
        if (has_coat) {
            factors.z = ltc_rect((*prepared).coat_transform * corners, normal);
        }
    } else {
        let specular = (*prepared).specular_transform;
        factors.x = ltc_disc(specular * centre, specular * half_x, specular * half_y, normal);
        let diffuse_normal = (*prepared).diffuse_normal;
        let diffuse_height = dot(centre, diffuse_normal);
        let diffuse_radius = length(vec2<f32>(
            dot(half_x, diffuse_normal),
            dot(half_y, diffuse_normal),
        ));
        if (diffuse_height + diffuse_radius > 0.0) {
            factors.y = ltc_disc(centre, half_x, half_y, diffuse_normal);
        }
        if (has_coat) {
            let coat = (*prepared).coat_transform;
            factors.z = ltc_disc(coat * centre, coat * half_x, coat * half_y, normal);
        }
    }
    return factors;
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
    prepared_surface: ptr<function, AreaSurface>,
    surface_ready: ptr<function, bool>,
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
    let half_x = light.shape.xyz;
    let half_y = cross(light.direction_type.xyz, normalize(half_x)) * light.shape.w;
    let centre = light.position_range.xyz - world_pos;
    let luminance = light.color_intensity.xyz * light.color_intensity.w * window;
    if (!*surface_ready) {
        *prepared_surface = prepare_area_surface(surface, view_dir);
        *surface_ready = true;
    }
    let factors = area_form_factors(
        light.direction_type.w, centre, half_x, half_y, prepared_surface, !(surface.clearcoat <= 0.0),
    );
    let specular = (*prepared_surface).specular_weight * factors.x;
    let diffuse = (*prepared_surface).diffuse_weight * factors.y;
    var transmitted = vec3<f32>(0.0);
    let thin_mask = surface_subsurface_mask(surface) * (1.0 - surface.metallic);
    if thin_mask > 0.0 {
        let back = -surface.normal;
        var back_form: f32;
        if light.direction_type.w < 3.5 {
            back_form = ltc_rect(mat4x3<f32>(
                centre - half_x - half_y, centre - half_x + half_y,
                centre + half_x + half_y, centre + half_x - half_y,
            ), back);
        } else {
            back_form = ltc_disc(centre, half_x, half_y, back);
        }
        if back_form > 0.0 {
            transmitted = thin_transmittance(profile, surface.thickness,
                thin_area_entry(light, world_pos, surface.normal, profile.transmission.w),
                max(dot(surface.normal, view_dir), 0.0))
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

    // The coat's geometry still depends on this light; its material terms do not.
    let coat = (*prepared_surface).coat_weight * factors.z * luminance;
    base = scale_pbr_lighting(base, (*prepared_surface).coat_transmission);
    base.specular = base.specular + coat;
    return base;
}
