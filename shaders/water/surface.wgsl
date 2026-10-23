// water/surface.wgsl - The water surface: a clipmap around the eye of each
// view, raised by the wave cascades, foaming where they fold, lit by the
// scene's lights and showing, bent and dimmed, the scene under it. While
// the eye is under a surface, the water's fog covers the view first, and
// the surface seen from under it opens a window to the scene above.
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
// What the scene drew before the water (water/scene.wgsl): its colour, in
// the units of `hdr`, and its depth.
@group(3) @binding(0) var scene_color: texture_2d<f32>;
@group(3) @binding(1) var scene_sampler: sampler;
@group(3) @binding(2) var scene_depth: texture_2d<f32>;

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
// The optical depth over a pixel the scene left empty: enough to take all
// the light.
const BOTTOMLESS: f32 = 1e4;
// The depth, m, over which the water fades in from where the scene meets it.
const SHORE_DEPTH: f32 = 0.1;
// Rounds of the search for the rest point the waves carry over a place, as
// `INVERSION_ROUNDS` in `acacia-water/src/sample.rs`.
const INVERSION_ROUNDS: u32 = 8u;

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

// Where `world` falls in the scene copies, as texture coordinates; outside
// [0, 1] off the view or behind the eye.
fn scene_uv(world: vec3<f32>) -> vec2<f32> {
    let clip = camera.view_proj * vec4<f32>(world, 1.0);
    if (clip.w <= 0.0) {
        return vec2<f32>(-1.0);
    }
    let ndc = clip.xy / clip.w;
    return vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
}

fn on_screen(uv: vec2<f32>) -> bool {
    return all(uv >= vec2<f32>(0.0)) && all(uv <= vec2<f32>(1.0));
}

fn scene_depth_at(uv: vec2<f32>) -> f32 {
    let size = vec2<i32>(textureDimensions(scene_depth));
    let texel = clamp(vec2<i32>(uv * vec2<f32>(size)), vec2<i32>(0), size - vec2<i32>(1));
    return textureLoad(scene_depth, texel, 0).x;
}

// The world point the scene drew at `uv` with depth `depth`.
fn scene_point(uv: vec2<f32>, depth: f32) -> vec3<f32> {
    let ndc = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, depth, 1.0);
    let world = camera.inv_view_proj * ndc;
    return world.xyz / world.w;
}

// The height of the water over `place`, m from the surface's origin: the
// waves carry the rest point that is the fixed point of
// `rest = place - sideways(rest)` over it.
fn surface_height(place: vec2<f32>) -> f32 {
    var rest = place;
    for (var attempt = 0u; attempt < INVERSION_ROUNDS; attempt = attempt + 1u) {
        rest = place - displacement(rest, BASE_SPACING).xz;
    }
    return surface.origin.y + displacement(rest, BASE_SPACING).y;
}

// Whether `point` lies under the surface, inside its footprint.
fn submerged(point: vec3<f32>) -> bool {
    let place = point.xz - surface.origin.xz;
    return all(abs(place) <= surface.half_footprint) && point.y < surface_height(place);
}

// How far, of `reach` m from `start` along `dir`, the ray stays in the
// water: a rising ray leaves it at its rest height.
fn water_path(start: vec3<f32>, dir: vec3<f32>, reach: f32) -> f32 {
    if (dir.y <= 0.0) {
        return reach;
    }
    return min(reach, max(surface.origin.y - start.y, 0.0) / dir.y);
}

// The light the water scatters toward `start` along `reach` m of the ray
// from it along `dir`, each point lit by the directional lights through the
// water above it, cd/m². Below the rest height the water lies over the ray
// as deep as at its rest; local lights are left to the surface.
fn in_scatter(start: vec3<f32>, dir: vec3<f32>, along_ray: f32) -> vec3<f32> {
    let reach = water_path(start, dir, along_ray);
    let extinction = surface.absorption + surface.scattering;
    let albedo = surface.scattering / max(extinction, vec3<f32>(EPSILON));
    let depth = max(surface.origin.y - start.y, 0.0);
    var radiance = vec3<f32>(0.0);
    let count = min(light_buffer.count, 256u);
    for (var index = 0u; index < count; index = index + 1u) {
        let light = light_buffer.lights[index];
        let n_dot_l = -normalize(light.direction_type.xyz).y;
        if (light.direction_type.w >= 0.5 || n_dot_l <= 0.0) {
            continue;
        }
        let light_refracted = refracted_cosine(n_dot_l);
        // The light's path to a point grows by `1 - k` m for each m along
        // the ray, so light and view lose `extinction * k` per m together.
        let k = 1.0 - dir.y / light_refracted;
        let entry = extinction * depth / light_refracted;
        let exit = entry + extinction * reach * k;
        var along = exp(-entry) * extinction * reach;
        if (abs(k) > 1e-4) {
            along = (exp(-entry) - exp(-exit)) / k;
        }
        let irradiance = light.color_intensity.xyz * light.color_intensity.w
            * atmosphere_light_transmittance(light.direction_type.w, light.params.z) * n_dot_l
            * (1.0 - fresnel(n_dot_l)) / light_refracted;
        radiance = radiance + irradiance * albedo / (4.0 * PI) * along;
    }
    return radiance;
}

struct FogVertex {
    @builtin(position) clip_position: vec4<f32>,
    // 1 while the surface crosses the near plane, so each pixel decides
    // whether it looks from under the water.
    @location(0) @interpolate(flat) waterline: u32,
};

// One triangle over the whole view while the eye is under the surface or
// the surface crosses the near plane, none otherwise: the vertex stage
// decides for the view once.
@vertex
fn vs_fog(@builtin(vertex_index) vertex: u32) -> FogVertex {
    var out: FogVertex;
    let eye = camera.camera_position;
    let place = eye.xz - surface.origin.xz;
    // How far the near plane's corners lie from the eye, m, doubled for the
    // slope of the waves across it.
    let near_reach = 2.0 * camera.near
        * length(vec3<f32>(1.0 / camera.proj[0][0], 1.0 / camera.proj[1][1], 1.0));
    let under = surface_height(place) - eye.y;
    out.waterline = select(0u, 1u, abs(under) <= near_reach);
    if (any(abs(place) > surface.half_footprint) || (under <= 0.0 && out.waterline == 0u)) {
        out.clip_position = vec4<f32>(0.0, 0.0, 2.0, 1.0);
        return out;
    }
    let x = f32(i32(vertex & 1u) * 4 - 1);
    let y = f32(i32(vertex & 2u) * 2 - 1);
    out.clip_position = vec4<f32>(x, y, 0.0, 1.0);
    return out;
}

// The scene the eye sees through the water around it: dimmed along the
// path in the water and covered by what the water scatters along it. At
// the waterline a pixel looks from where its ray leaves the near plane,
// and only from under the water.
@fragment
fn fs_fog(in: FogVertex) -> @location(0) vec4<f32> {
    let here = in.clip_position.xy / vec2<f32>(textureDimensions(scene_depth));
    var start = camera.camera_position;
    if (in.waterline == 1u) {
        start = scene_point(here, 0.0);
        if (!submerged(start)) {
            discard;
        }
    }
    let depth = scene_depth_at(here);
    let ray = scene_point(here, depth) - start;
    let dir = normalize(ray);
    let reach = water_path(start, dir, select(length(ray), BOTTOMLESS, depth >= 1.0));
    let extinction = surface.absorption + surface.scattering;
    let scene = textureSampleLevel(scene_color, scene_sampler, here, 0.0).rgb;
    let fogged = scene * exp(-extinction * reach) + in_scatter(start, dir, reach) * camera.pre_exposure;
    return vec4<f32>(min(fogged, vec3<f32>(MAX_RADIANCE)), 1.0);
}

// The surface seen from the water under it: the scene above through its
// window, where the view leaves the water bent, and past the critical
// angle only the water's own light, mirrored; all of it seen through the
// water between the eye and the surface. Foam closes the window.
fn under_side(in: VertexOutput, normal: vec3<f32>, view_dir: vec3<f32>, foam: f32) -> vec3<f32> {
    let inward = -normal;
    let cos_water = max(dot(inward, view_dir), 1e-4);
    let sin_air2 = WATER_IOR * WATER_IOR * (1.0 - cos_water * cos_water);
    var reflected = 1.0;
    var above = vec3<f32>(0.0);
    if (sin_air2 < 1.0) {
        reflected = fresnel(sqrt(1.0 - sin_air2));
        let here = in.clip_position.xy / vec2<f32>(textureDimensions(scene_depth));
        let behind_depth = scene_depth_at(here);
        let behind = select(
            distance(in.world_position, scene_point(here, behind_depth)),
            BOTTOMLESS,
            behind_depth >= 1.0,
        );
        let out = refract(-view_dir, inward, WATER_IOR);
        var uv = scene_uv(in.world_position + out * behind);
        if (!on_screen(uv) || scene_depth_at(uv) <= in.clip_position.z) {
            uv = here;
        }
        above = textureSampleLevel(scene_color, scene_sampler, uv, 0.0).rgb * (1.0 - foam);
    }
    let mirrored = in_scatter(in.world_position, reflect(-view_dir, inward), BOTTOMLESS)
        * camera.pre_exposure;
    let eye = camera.camera_position;
    let path = water_path(eye, -view_dir, distance(eye, in.world_position));
    let extinction = surface.absorption + surface.scattering;
    let seen = (1.0 - reflected) * above + reflected * mirrored;
    return seen * exp(-extinction * path) + in_scatter(eye, -view_dir, path) * camera.pre_exposure;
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
    // An eye under the surface sees its under side.
    if (dot(normal, view_dir) < 0.0 && camera.camera_position.y < in.world_position.y) {
        return vec4<f32>(min(under_side(in, normal, view_dir, foam), vec3<f32>(MAX_RADIANCE)), 1.0);
    }
    let n_dot_v = max(dot(normal, view_dir), 1e-4);
    let extinction = surface.absorption + surface.scattering;
    let albedo = surface.scattering / max(extinction, vec3<f32>(EPSILON));
    let view_transmission = 1.0 - fresnel(n_dot_v);
    let view_refracted = refracted_cosine(n_dot_v);

    // The scene under the water: straight behind the pixel, and where the
    // view bends to as it enters, unless what the scene drew there stands
    // in front of the water.
    let here = in.clip_position.xy / vec2<f32>(textureDimensions(scene_depth));
    let behind_depth = scene_depth_at(here);
    let behind = scene_point(here, behind_depth);
    var bottom_uv = here;
    var bottom_depth = behind_depth;
    if (behind_depth < 1.0) {
        let bent = refract(-view_dir, normal, 1.0 / WATER_IOR);
        let bent_uv = scene_uv(in.world_position + bent * distance(in.world_position, behind));
        let bent_depth = scene_depth_at(bent_uv);
        if (on_screen(bent_uv) && bent_depth > in.clip_position.z) {
            bottom_uv = bent_uv;
            bottom_depth = bent_depth;
        }
    }
    let path = distance(in.world_position, scene_point(bottom_uv, bottom_depth));
    let optical_depth = select(extinction * path, vec3<f32>(BOTTOMLESS), bottom_depth >= 1.0);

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
        let irradiance = light.color_intensity.xyz * light.color_intensity.w
            * atmosphere_light_transmittance(light.direction_type.w, light.params.z) * attenuation * n_dot_l;
        let half_dir = normalize(view_dir + light_dir);
        let n_dot_h = max(dot(normal, half_dir), 0.0);
        let specular = ggx_distribution(n_dot_h, alpha) * smith_visibility(n_dot_v, n_dot_l, alpha)
            * fresnel(dot(half_dir, view_dir));
        // Single scattering in a uniform water body, along the view down to
        // the scene, each point lit through the water above it.
        let light_refracted = refracted_cosine(n_dot_l);
        let reach = 1.0 - exp(-optical_depth * (1.0 + view_refracted / max(light_refracted, EPSILON)));
        let body = albedo / (4.0 * PI) * (1.0 - fresnel(n_dot_l)) * view_transmission
            / (WATER_IOR * WATER_IOR * (light_refracted + view_refracted)) * reach;
        let water = specular + body;
        radiance = radiance + irradiance * mix(water, vec3<f32>(FOAM_ALBEDO / PI), foam);
    }
    // What lies under the water shows through it, dimmed along the path and
    // by the surface, where no foam covers it.
    let under = textureSampleLevel(scene_color, scene_sampler, bottom_uv, 0.0).rgb;
    let through = under * exp(-optical_depth) * view_transmission * (1.0 - foam);
    // `hdr` and its copy hold cd/m² times the camera's pre-exposure.
    let lit = min(radiance * camera.pre_exposure + through, vec3<f32>(MAX_RADIANCE));
    // Where the scene rises to meet the water, the water fades out.
    let shore = select(saturate((in.world_position.y - behind.y) / SHORE_DEPTH), 1.0, behind_depth >= 1.0);
    let scene = textureSampleLevel(scene_color, scene_sampler, here, 0.0).rgb;
    return vec4<f32>(mix(scene, lit, shore), 1.0);
}
