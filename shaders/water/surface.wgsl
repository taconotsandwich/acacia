// water/surface.wgsl - The water surface: a clipmap around the eye of each
// view, raised by the wave cascades, foaming where they fold and lit by the
// scene's lights.
//
// The clipmap needs no vertex buffer. Level 0 is a GRID x GRID cell square
// of BASE_SPACING cells around the eye; each further level doubles the
// spacing and is a ring around the level inside it. Every level snaps to
// the grid of the next, and near its outer edge morphs its odd vertices
// onto that grid, so neighbouring levels meet without cracks. A lake draws
// only the cells near its footprint and only the pixels inside it.
#import "../common/uniforms.wgsl"
#import "../common/math.wgsl"
#import "../light/types.wgsl"

struct SurfaceUniforms {
    // Where the surface rests, world m.
    origin: vec3<f32>,
    // Slope variance of the waves finer than the finest cascade.
    tail_slope_variance: f32,
    // Side of each cascade's periodic patch, m.
    patch_sizes: vec4<f32>,
    // Texels along each cascade's side.
    resolutions: vec4<u32>,
    // The shortest wave each cascade carries, m.
    shortest_waves: vec4<f32>,
    // Slope variance of the waves each cascade carries.
    slope_variances: vec4<f32>,
    // Absorption of the water body, per m.
    absorption: vec3<f32>,
    // The Jacobian of the cascades' sideways motion under which the water
    // foams.
    foam_threshold: f32,
    // Scattering of the water body, per m.
    scattering: vec3<f32>,
    // How far the cascades pull the water sideways.
    choppiness: f32,
    // Half the size of a lake along world X and Z, m, about the origin; the
    // largest float for an ocean.
    half_footprint: vec2<f32>,
};

@group(2) @binding(0) var<uniform> surface: SurfaceUniforms;
// Each texel holds (dx, height, dz), m, at the patch point it stands for.
@group(2) @binding(1) var cascade0: texture_2d<f32>;
@group(2) @binding(2) var cascade1: texture_2d<f32>;
@group(2) @binding(3) var cascade2: texture_2d<f32>;
@group(2) @binding(4) var cascade3: texture_2d<f32>;

const CASCADES: u32 = 4u;
// Cells along a level's side.
const GRID: i32 = 64;
// Spacing of level 0, m.
const BASE_SPACING: f32 = 0.25;
const LEVEL_ZERO_VERTICES: u32 = 24576u;
// Where a level starts and finishes morphing onto the next level's grid,
// in cells of its own from the eye.
const MORPH_START: f32 = 22.0;
const MORPH_END: f32 = 30.0;
// The six corners of a cell's two triangles, as bit masks over the corner
// index: x is set for corners 1, 4 and 5, z for corners 2, 3 and 5.
const CORNER_X: u32 = 50u;
const CORNER_Z: u32 = 44u;

const WATER_IOR: f32 = 1.333;
const WATER_F0: f32 = ((WATER_IOR - 1.0) / (WATER_IOR + 1.0)) * ((WATER_IOR - 1.0) / (WATER_IOR + 1.0));
// The smoothest the surface gets, as GGX roughness.
const MIN_ALPHA: f32 = 0.02;
// Fresh sea foam: a diffuse white.
const FOAM_ALBEDO: f32 = 0.55;
// Interim: keep the scene colour inside what a half-float target holds.
const MAX_RADIANCE: f32 = 65000.0;

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) world_position: vec3<f32>,
    // The rest point under the vertex, m from the surface's origin.
    @location(1) local: vec2<f32>,
};

fn texel(cascade: u32, coord: vec2<i32>) -> vec3<f32> {
    switch cascade {
        case 0u: {
            return textureLoad(cascade0, coord, 0).xyz;
        }
        case 1u: {
            return textureLoad(cascade1, coord, 0).xyz;
        }
        case 2u: {
            return textureLoad(cascade2, coord, 0).xyz;
        }
        default: {
            return textureLoad(cascade3, coord, 0).xyz;
        }
    }
}

// The cascade's displacement at `local`, bilinear between the texels of its
// periodic patch. Resolutions are powers of two, so a mask wraps the patch.
fn cascade_sample(cascade: u32, local: vec2<f32>) -> vec3<f32> {
    let resolution = i32(surface.resolutions[cascade]);
    let cell = fract(local / surface.patch_sizes[cascade]) * f32(resolution);
    let base = floor(cell);
    let blend = cell - base;
    let wrap = vec2<i32>(resolution - 1);
    let low = vec2<i32>(base) & wrap;
    let high = (low + vec2<i32>(1)) & wrap;
    let near = mix(texel(cascade, low), texel(cascade, vec2<i32>(high.x, low.y)), blend.x);
    let far = mix(texel(cascade, vec2<i32>(low.x, high.y)), texel(cascade, high), blend.x);
    return mix(near, far, blend.y);
}

// How much of the cascade a sample `footprint` m wide carries: all of it
// while its shortest wave spans four footprints, none once it spans two.
fn cascade_weight(cascade: u32, footprint: f32) -> f32 {
    return saturate(surface.shortest_waves[cascade] / (2.0 * footprint) - 1.0);
}

fn displacement(local: vec2<f32>, footprint: f32) -> vec3<f32> {
    var sum = vec3<f32>(0.0);
    for (var cascade = 0u; cascade < CASCADES; cascade = cascade + 1u) {
        let weight = cascade_weight(cascade, footprint);
        if (weight > 0.0) {
            sum = sum + weight * cascade_sample(cascade, local);
        }
    }
    return sum;
}

// The cell of a ring level: the GRID x GRID square less the GRID / 2 square
// hole at `hole` where the level inside it lies. The rows above and below
// the hole come first, then the cells left and right of it.
fn ring_cell(cell: u32, hole: vec2<i32>) -> vec2<i32> {
    let side = u32(GRID);
    let half = side / 2u;
    if (cell < side * half) {
        let row = i32(cell / side);
        let column = i32(cell % side);
        return vec2<i32>(column, select(row + i32(half), row, row < hole.y));
    }
    let rest = cell - side * half;
    let row = i32(rest / half);
    let column = i32(rest % half);
    return vec2<i32>(select(column + i32(half), column, column < hole.x), hole.y + row);
}

// Level 0 is drawn by the vertices below LEVEL_ZERO_VERTICES; each ring by
// one instance of the vertices above, level `instance + 1`.
@vertex
fn vs_main(
    @builtin(vertex_index) vertex: u32,
    @builtin(instance_index) instance: u32,
) -> VertexOutput {
    var out: VertexOutput;
    var level = 0u;
    var cell = vertex / 6u;
    if (vertex >= LEVEL_ZERO_VERTICES) {
        level = instance + 1u;
        cell = (vertex - LEVEL_ZERO_VERTICES) / 6u;
    }
    let corner = vertex % 6u;
    // Powers of two, so every level agrees exactly on the grids it shares.
    let spacing = ldexp(BASE_SPACING, i32(level));
    let eye = camera.camera_position.xz;
    let eye_cells = ldexp(eye * (1.0 / BASE_SPACING), vec2<i32>(-i32(level)));
    // The level starts on the next level's grid, half a level from the eye.
    let coarse = vec2<i32>(floor(eye_cells * 0.5));
    let origin = 2 * coarse - vec2<i32>(GRID / 2);
    var cell_coord = vec2<i32>(i32(cell % u32(GRID)), i32(cell / u32(GRID)));
    if (level > 0u) {
        // The ring's nearest cell lies past the far plane: draw nothing.
        if (f32(GRID / 4 - 2) * spacing > camera.far) {
            out.clip_position = vec4<f32>(0.0, 0.0, 2.0, 1.0);
            return out;
        }
        let hole = vec2<i32>(GRID / 4) + vec2<i32>(floor(eye_cells)) - 2 * coarse;
        cell_coord = ring_cell(cell, hole);
    }
    // A cell more than a cell clear of a lake's footprint draws nothing; a
    // morph moves a vertex by at most a cell.
    let cell_rest = vec2<f32>(origin + cell_coord) * spacing - surface.origin.xz;
    if (any(cell_rest - spacing > surface.half_footprint)
        || any(cell_rest + 2.0 * spacing < -surface.half_footprint)) {
        out.clip_position = vec4<f32>(0.0, 0.0, 2.0, 1.0);
        return out;
    }
    let grid = origin + cell_coord
        + vec2<i32>(i32((CORNER_X >> corner) & 1u), i32((CORNER_Z >> corner) & 1u));
    let offset = abs(eye_cells - vec2<f32>(grid));
    let morph = saturate((max(offset.x, offset.y) - MORPH_START) / (MORPH_END - MORPH_START));
    let odd = vec2<f32>(grid & vec2<i32>(1));
    let rest = (vec2<f32>(grid) - odd * morph) * spacing;
    // Wider than the cells near each level's outer edge, and the same on
    // both sides of the seam between two levels.
    let footprint = max(BASE_SPACING, length(rest - eye) * 4.0 / f32(GRID));
    let local = rest - surface.origin.xz;
    let lift = displacement(local, footprint);
    let world_position = vec3<f32>(rest.x + lift.x, surface.origin.y + lift.y, rest.y + lift.z);
    out.clip_position = camera.view_proj * vec4<f32>(world_position, 1.0);
    out.world_position = world_position;
    out.local = local;
    return out;
}

fn fresnel(cos_theta: f32) -> f32 {
    return WATER_F0 + (1.0 - WATER_F0) * pow(1.0 - saturate(cos_theta), 5.0);
}

fn ggx_distribution(n_dot_h: f32, alpha: f32) -> f32 {
    let alpha2 = alpha * alpha;
    let denominator = n_dot_h * n_dot_h * (alpha2 - 1.0) + 1.0;
    return alpha2 / (PI * denominator * denominator);
}

// Height-correlated Smith visibility, with the 1 / (4 NoV NoL) folded in.
fn smith_visibility(n_dot_v: f32, n_dot_l: f32, alpha: f32) -> f32 {
    let alpha2 = alpha * alpha;
    let view = n_dot_l * sqrt(n_dot_v * n_dot_v * (1.0 - alpha2) + alpha2);
    let light = n_dot_v * sqrt(n_dot_l * n_dot_l * (1.0 - alpha2) + alpha2);
    return 0.5 / max(view + light, EPSILON);
}

// Cosine to the normal of a ray refracted into the water.
fn refracted_cosine(cos_theta: f32) -> f32 {
    return sqrt(max(1.0 - (1.0 - cos_theta * cos_theta) / (WATER_IOR * WATER_IOR), 0.0));
}

// The probability a standard normal variable falls under `z`, through
// Abramowitz and Stegun's 7.1.26 error function, as `normal_cdf` in
// `acacia-water/src/gpu/surface.rs`.
fn normal_cdf(z: f32) -> f32 {
    let x = abs(z) / sqrt(2.0);
    let t = 1.0 / (1.0 + 0.3275911 * x);
    let series = t * (0.2548296 + t * (-0.2844967 + t * (1.421414 + t * (-1.453152 + t * 1.061405))));
    let erf = 1.0 - series * exp(-x * x);
    return 0.5 * (1.0 + select(-erf, erf, z >= 0.0));
}

fn light_attenuation(distance: f32, range: f32) -> f32 {
    if (range <= 0.0) {
        return 1.0;
    }
    let ratio = distance / range;
    let ratio2 = ratio * ratio;
    let falloff = saturate(1.0 - ratio2 * ratio2);
    return (falloff * falloff) / max(distance * distance, EPSILON);
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let footprint = max(length(dpdx(in.local)), length(dpdy(in.local)));
    // A lake holds no water outside its footprint.
    if (any(abs(in.local) > surface.half_footprint)) {
        discard;
    }
    var tangent_x = vec3<f32>(1.0, 0.0, 0.0);
    var tangent_z = vec3<f32>(0.0, 0.0, 1.0);
    // Slope variance of the cascades' waves the pixel cannot resolve.
    var unresolved = 0.0;
    for (var cascade = 0u; cascade < CASCADES; cascade = cascade + 1u) {
        let weight = cascade_weight(cascade, footprint);
        unresolved = unresolved + (1.0 - weight) * surface.slope_variances[cascade];
        if (weight <= 0.0) {
            continue;
        }
        let step = surface.patch_sizes[cascade] / f32(surface.resolutions[cascade]);
        let along_x = vec2<f32>(step, 0.0);
        let along_z = vec2<f32>(0.0, step);
        let d_dx = cascade_sample(cascade, in.local + along_x) - cascade_sample(cascade, in.local - along_x);
        let d_dz = cascade_sample(cascade, in.local + along_z) - cascade_sample(cascade, in.local - along_z);
        tangent_x = tangent_x + weight * d_dx / (2.0 * step);
        tangent_z = tangent_z + weight * d_dz / (2.0 * step);
    }
    let normal = normalize(cross(tangent_z, tangent_x));
    // The waves the pixel cannot resolve roughen it instead.
    let slope_variance = surface.tail_slope_variance + unresolved;
    let alpha = sqrt(max(slope_variance, MIN_ALPHA * MIN_ALPHA));
    // Foam covers the part of the pixel where the Jacobian of the sideways
    // motion falls under the threshold: the resolved waves give it here, the
    // unresolved spread it normally by choppiness times their slope.
    let jacobian = tangent_x.x * tangent_z.z - tangent_z.x * tangent_x.z;
    let spread = max(surface.choppiness * sqrt(unresolved), 1e-4);
    let foam = normal_cdf((surface.foam_threshold - jacobian) / spread);
    let view_dir = normalize(camera.camera_position - in.world_position);
    let n_dot_v = max(dot(normal, view_dir), 1e-4);
    let extinction = surface.absorption + surface.scattering;
    let albedo = surface.scattering / max(extinction, vec3<f32>(EPSILON));
    let view_transmission = 1.0 - fresnel(n_dot_v);
    let view_refracted = refracted_cosine(n_dot_v);

    var radiance = vec3<f32>(0.0);
    let count = min(light_buffer.count, 256u);
    for (var index = 0u; index < count; index = index + 1u) {
        let light = light_buffer.lights[index];
        // Rect and disc lights (types 3 and 4) carry luminance over an
        // area, which this point-light loop cannot shade.
        if (light.direction_type.w > 2.5) {
            continue;
        }
        var light_dir: vec3<f32>;
        var attenuation = 1.0;
        if (light.direction_type.w < 0.5) {
            light_dir = normalize(-light.direction_type.xyz);
        } else {
            let to_light = light.position_range.xyz - in.world_position;
            let distance = length(to_light);
            light_dir = to_light / max(distance, EPSILON);
            attenuation = light_attenuation(distance, light.position_range.w);
            if (light.direction_type.w > 1.5) {
                let cos_angle = dot(-light_dir, normalize(light.direction_type.xyz));
                let cos_inner = light.spot_angles.x;
                let cos_outer = light.spot_angles.y;
                attenuation = attenuation
                    * saturate((cos_angle - cos_outer) / max(cos_inner - cos_outer, EPSILON));
            }
        }
        let n_dot_l = dot(normal, light_dir);
        if (n_dot_l <= 0.0) {
            continue;
        }
        let irradiance = light.color_intensity.xyz * light.color_intensity.w * attenuation * n_dot_l;
        let half_dir = normalize(view_dir + light_dir);
        let n_dot_h = max(dot(normal, half_dir), 0.0);
        let specular = ggx_distribution(n_dot_h, alpha) * smith_visibility(n_dot_v, n_dot_l, alpha)
            * fresnel(dot(half_dir, view_dir));
        // Single scattering in a deep, uniform water body.
        let body = albedo / (4.0 * PI) * (1.0 - fresnel(n_dot_l)) * view_transmission
            / (WATER_IOR * WATER_IOR * (refracted_cosine(n_dot_l) + view_refracted));
        let water = specular + body;
        radiance = radiance + irradiance * mix(water, vec3<f32>(FOAM_ALBEDO / PI), foam);
    }
    // `hdr` holds cd/m² × pre_exposure, so the light (in nits) takes the
    // camera's exposure before the clamp.
    return vec4<f32>(min(radiance * camera.pre_exposure, vec3<f32>(MAX_RADIANCE)), 1.0);
}
