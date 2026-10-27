// post/ssr.wgsl - Screen-Space Reflections via hierarchical-Z (HiZ) traversal
//
// The reflected ray's screen-space segment is walked across a min-depth HiZ
// pyramid (built by the SSR-owned ssr_hiz prepass from depth_linear) with a
// cell-perfect DDA. At each mip the ray advances to the next pyramid-cell
// boundary. The hit shell is `0 < surf.z - ray.z < thickness` in VIEW space
// (the ray just behind the visible surface), identical to the linear march. If the
// ray's segment in a cell cannot enter that shell against the cell's nearest
// (min-depth) surface -- it is entirely in front of that nearest surface -- the
// whole cell is empty, so we step over it and climb to a coarser
// mip for larger strides. Otherwise a surface may lie inside, so we descend a
// mip to refine; reaching mip 0 inside the shell is a hit. Empty space is thus
// skipped in O(log) coarse steps instead of the old uniform linear stepping. On
// miss the bound environment cubemap is sampled in the reflected direction (IBL
// prefilter when available, raw skybox otherwise), preserving the env-map
// fallback contract.
//
// Depth convention: perspective_rh -> NDC depth in [0,1] with near=0, far=1
// (smaller == nearer), and clip.w == -view_z so a point projects only when
// view_z < 0. View Z is negative away from the camera (larger == nearer); the
// pyramid stores the per-cell minimum NDC depth = the nearest surface.

#import "../common/screen_uv.wgsl"
#import "../common/constants.wgsl"
#import "../common/gbuffer_codec.wgsl"

struct SsrParams {
    proj: mat4x4<f32>,
    inv_proj: mat4x4<f32>,
    inv_view: mat4x4<f32>,
    view: mat4x4<f32>,
    prev_view_proj: mat4x4<f32>,
    inv_prev_view_proj: mat4x4<f32>,
    viewport_size: vec2<f32>,
    max_steps: u32,
    thickness: f32,
    max_distance: f32,
    exposure_ratio: f32,
    hiz_mip_count: u32,
    history_valid: u32,

};

@group(0) @binding(0) var depth_tex: texture_2d<f32>;
@group(0) @binding(1) var normal_tex: texture_2d<u32>;
@group(0) @binding(2) var mr_tex: texture_2d<u32>;
@group(0) @binding(3) var hdr_tex: texture_2d<f32>;
@group(0) @binding(4) var output_tex: texture_storage_2d<rgba16float, write>;
@group(0) @binding(5) var<uniform> params: SsrParams;
@group(0) @binding(6) var prev_depth_tex: texture_2d<f32>;
@group(0) @binding(8) var<storage, read> hiz_pyramid: array<f32>;

fn reconstruct_view_pos(uv: vec2<f32>, depth: f32) -> vec3<f32> {
    let ndc = vec4<f32>(uv_to_ndc(uv), depth, 1.0);
    let view = params.inv_proj * ndc;
    return view.xyz / view.w;
}

fn project_to_uv(view_pos: vec3<f32>) -> vec3<f32> {
    let clip = params.proj * vec4<f32>(view_pos, 1.0);
    let ndc = clip.xyz / clip.w;
    return vec3<f32>(ndc_to_uv(ndc.xy), ndc.z);
}

fn saturate_f32(x: f32) -> f32 {
    return clamp(x, 0.0, 1.0);
}

// Dimensions of HiZ mip `m`: max(base >> m, 1). Mirrors mip_dims() in
// acacia-post::hiz and sample_hiz() in shaders/cull/gpu_cull.wgsl.
fn hiz_mip_dims(mip: u32) -> vec2<u32> {
    let base = vec2<u32>(textureDimensions(depth_tex));
    return vec2<u32>(max(base.x >> mip, 1u), max(base.y >> mip, 1u));
}

// Element offset of mip `m` in the flat pyramid: summed element count of all
// preceding mips. Mirrors mip_offset_elements()/sample_hiz().
fn hiz_mip_offset(mip: u32) -> u32 {
    let base = vec2<u32>(textureDimensions(depth_tex));
    var offset = 0u;
    for (var i = 0u; i < mip; i = i + 1u) {
        let w = max(base.x >> i, 1u);
        let h = max(base.y >> i, 1u);
        offset = offset + w * h;
    }
    return offset;
}

// Min (nearest) stored depth of the cell containing integer cell coord `cell`
// at mip `mip`. `cell` is clamped to the mip extent.
fn hiz_load(cell: vec2<i32>, mip: u32) -> f32 {
    let dims = hiz_mip_dims(mip);
    let x = u32(clamp(cell.x, 0, i32(dims.x) - 1));
    let y = u32(clamp(cell.y, 0, i32(dims.y) - 1));
    return hiz_pyramid[hiz_mip_offset(mip) + y * dims.x + x];
}

// Sample the environment map in the reflected direction, transforming the
// view-space reflect vector into world space via the camera inverse-view
// matrix. Returns the env color modulated by the configured intensity.
//
// When the bound cubemap is a prefiltered specular environment (the
// usual case once IBL is wired up), `roughness` drives mip selection so
// glossier surfaces get the sharp specular mip and rougher surfaces get
// a blurrier reflection that matches their BRDF lobe. When the bound
// cube is a raw skybox (no prefilter), `env_mip_max == 0` and the
// shader collapses to mip 0, matching the pre-IBL behaviour exactly.
struct TraceResult {
    hit: bool,
    uv: vec2<f32>,
};

// A reflection cannot hit the surface it is departing. Reject candidates in
// that surface's tangent-plane depth shell, including neighbouring texels.
// Reconstructing the sample's near point supports perspective and orthographic
// projections without moving the reflected ray or changing its thickness.
fn outside_origin_surface(origin: vec3<f32>, normal: vec3<f32>,
                          uv: vec2<f32>, surface: vec3<f32>) -> bool {
    let near = reconstruct_view_pos(uv, 0.0);
    let direction = surface - near;
    let plane_offset = dot(normal, origin - near);
    let plane_direction = dot(normal, direction);
    if abs(plane_direction) <= EPSILON {
        // A distinct parallel plane cannot be the sampled origin sheet.
        return abs(plane_offset) > EPSILON;
    }
    let plane_t = plane_offset / plane_direction;
    if plane_t <= 0.0 {
        return true; // The origin sheet is before this pixel's near clip.
    }
    let plane_z = near.z + direction.z * plane_t;
    return surface.z - plane_z > params.thickness;
}

// Linear (uniform-step) screen-space march. Fallback when no HiZ pyramid is
// bound (hiz_mip_count == 0). Marches in view space and projects each step.
fn trace_linear(ray_start: vec3<f32>, reflect_dir: vec3<f32>, normal: vec3<f32>, dims: vec2<u32>) -> TraceResult {
    var result = TraceResult(false, vec2<f32>(0.0));
    let step_size = params.max_distance / f32(params.max_steps);
    for (var i = 1u; i <= params.max_steps; i = i + 1u) {
        let ray_pos = ray_start + reflect_dir * step_size * f32(i);
        let projected = project_to_uv(ray_pos);
        if projected.x < 0.0 || projected.x > 1.0 || projected.y < 0.0 || projected.y > 1.0 {
            break;
        }
        let sample_coord = vec2<i32>(projected.xy * vec2<f32>(dims));
        if sample_coord.x < 0 || sample_coord.y < 0 ||
           sample_coord.x >= i32(dims.x) || sample_coord.y >= i32(dims.y) {
            break;
        }
        let scene_depth = textureLoad(depth_tex, sample_coord, 0).r;
        let scene_view = reconstruct_view_pos(projected.xy, scene_depth);
        let depth_diff = ray_pos.z - scene_view.z;
        let sample_uv = (vec2<f32>(sample_coord) + 0.5) / vec2<f32>(dims);
        let surface = reconstruct_view_pos(sample_uv, scene_depth);
        if depth_diff < 0.0 && depth_diff > -params.thickness
            && outside_origin_surface(ray_start, normal, sample_uv, surface) {
            result.hit = true;
            result.uv = projected.xy;
            return result;
        }
    }
    return result;
}

// Liang-Barsky clip of the parametric segment p0 + d*t (t in [0,1]) against
// the [0,1]^2 screen box. Returns the clipped (t_enter, t_exit); t_enter >
// t_exit means the segment misses the box.
fn clip_to_screen(p0: vec2<f32>, d: vec2<f32>) -> vec2<f32> {
    var t0 = 0.0;
    var t1 = 1.0;
    // Edges: left, right, bottom, top of the unit box.
    let p = array<f32, 4>(-d.x, d.x, -d.y, d.y);
    let q = array<f32, 4>(p0.x, 1.0 - p0.x, p0.y, 1.0 - p0.y);
    for (var i = 0; i < 4; i = i + 1) {
        let pi = p[i];
        let qi = q[i];
        if abs(pi) < 1e-12 {
            if qi < 0.0 {
                return vec2<f32>(1.0, 0.0); // parallel & outside
            }
        } else {
            let r = qi / pi;
            if pi < 0.0 {
                t0 = max(t0, r);
            } else {
                t1 = min(t1, r);
            }
        }
    }
    return vec2<f32>(t0, t1);
}

// True hierarchical-Z screen-space ray march. The reflected ray's endpoints are
// projected to screen-UV + NDC depth, the segment is clipped to the screen box
// (which also reconditions the parametrisation away from the near-plane
// singularity), then a cell-perfect DDA walks the HiZ mip chain: at each cell
// the stored min (nearest) depth decides whether the whole cell is empty in
// front of the ray (skip the cell and climb a mip for a bigger stride) or may
// contain the surface (descend a mip; at mip 0 confirm the view-space thickness
// hit). Empty space is crossed in O(log) coarse hops; hits localise to a texel.
//
// q0/q1 are the (screen-clipped) projected endpoints: xy in [0,1] screen UV
// (y-down), z in [0,1] NDC depth. The march parameter t runs 0..1 along q0->q1.
fn trace_hiz(q0: vec3<f32>, q1: vec3<f32>, origin: vec3<f32>, normal: vec3<f32>) -> TraceResult {
    var result = TraceResult(false, vec2<f32>(0.0));

    let dir = q1 - q0;
    if abs(dir.x) < 1e-7 && abs(dir.y) < 1e-7 {
        return result;
    }

    let base = vec2<f32>(textureDimensions(depth_tex));
    let max_mip = i32(params.hiz_mip_count) - 1;
    let step_dir = vec2<f32>(sign(dir.x), sign(dir.y));
    let origin_cell = floor(q0.xy * base);

    // Start just past the originating texel so the ray does not self-intersect
    // the surface it reflects off (a camera-facing mirror would otherwise latch
    // onto its own pixel). Rays that never leave the origin texel start beyond
    // t = 1 and miss -> env fallback.
    let ob = (origin_cell + max(step_dir, vec2<f32>(0.0))) / base;
    var t_o = vec2<f32>(1e30, 1e30);
    if abs(dir.x) > 1e-7 { t_o.x = (ob.x - q0.x) / dir.x; }
    if abs(dir.y) > 1e-7 { t_o.y = (ob.y - q0.y) / dir.y; }
    var t = max(min(t_o.x, t_o.y), 0.0) + 1e-5;

    var mip = 0;
    var iter = 0u;
    loop {
        if iter >= params.max_steps || t >= 1.0 {
            break;
        }
        iter = iter + 1u;

        let pos = q0 + dir * t;
        if pos.x < 0.0 || pos.x > 1.0 || pos.y < 0.0 || pos.y > 1.0 {
            break;
        }

        let mip_u = u32(mip);
        let mdims = vec2<f32>(hiz_mip_dims(mip_u));
        // Nudge the cell lookup half a base-texel along travel so positions
        // landing exactly on a cell boundary resolve to the forward cell
        // consistently (avoids GPU/CPU floor() boundary divergence and
        // re-processing the cell we just stepped out of).
        let nudged = pos.xy + step_dir * (0.5 / base);
        let cell = floor(nudged * mdims);

        // t at which the ray leaves this cell along the faster-crossing axis.
        let nb = (cell + max(step_dir, vec2<f32>(0.0))) / mdims;
        var tm = vec2<f32>(1e30, 1e30);
        if abs(dir.x) > 1e-7 { tm.x = (nb.x - q0.x) / dir.x; }
        if abs(dir.y) > 1e-7 { tm.y = (nb.y - q0.y) / dir.y; }
        let t_exit = max(min(tm.x, tm.y), t + 1e-6);

        let cell_depth = hiz_load(vec2<i32>(cell), mip_u);
        let z_enter = q0.z + dir.z * t;
        let z_exit = q0.z + dir.z * t_exit;

        // View-space depth test, matching the linear march thickness window.
        // View Z is negative away from the camera (larger == nearer). Hit shell
        // is `0 < surf.z - ray.z < thickness` (ray behind visible surface).
        let cell_uv = (cell + vec2<f32>(0.5)) / mdims;
        let surface = reconstruct_view_pos(cell_uv, cell_depth);
        let surf_z = surface.z;
        let r_a = reconstruct_view_pos(cell_uv, z_enter).z;
        let r_b = reconstruct_view_pos(cell_uv, z_exit).z;
        let r_lo = min(r_a, r_b);
        let r_hi = max(r_a, r_b);

        let valid_cell = cell_depth > 0.0 && cell_depth < 1.0;
        // A min-depth cell proves empty space only in front of its nearest
        // surface. A ray behind that surface may still hit a farther sibling,
        // so descend before applying the finite behind-surface shell at mip0.
        if cell_depth >= 1.0 || (valid_cell && r_lo >= surf_z) {
            t = t_exit;
            mip = min(mip + 1, max_mip);
        } else if mip > 0 {
            mip = mip - 1;
        } else if !valid_cell || r_hi <= surf_z - params.thickness {
            t = t_exit;
            mip = min(mip + 1, max_mip);
        } else if outside_origin_surface(origin, normal, cell_uv, surface) {
            result.hit = true;
            result.uv = cell_uv;
            return result;
        } else {
            t = t_exit;
            mip = min(mip + 1, max_mip);
        }
    }

    return result;
}

@compute @workgroup_size(8, 8, 1)
fn cs_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = textureDimensions(output_tex);
    if gid.x >= dims.x || gid.y >= dims.y {
        return;
    }

    let coord = vec2<i32>(gid.xy);
    let uv = (vec2<f32>(gid.xy) + 0.5) / vec2<f32>(dims);

    if params.history_valid == 0u {
        textureStore(output_tex, coord, vec4<f32>(0.0));
        return;
    }
    let depth = textureLoad(depth_tex, coord, 0).r;

    // Skip sky pixels — the env map already covers them via the skybox pass.
    if depth >= 1.0 || depth <= 0.0 {
        textureStore(output_tex, coord, vec4<f32>(0.0));
        return;
    }

    // Only reflect for somewhat reflective surfaces.
    let mr = gbuffer_mr(textureLoad(mr_tex, coord, 0)).xy;
    let roughness = mr.g;
    if roughness > 0.5 {
        textureStore(output_tex, coord, vec4<f32>(0.0));
        return;
    }

    let view_pos = reconstruct_view_pos(uv, depth);
    // GBuffer stores world-space normals (see shaders/pbr/gbuffer.wgsl),
    // so transform into view-space for the screen-space ray march below.
    // params.view is a rigid (rotation+translation) matrix, so the .xyz of
    // (view * vec4(n, 0)) is the correctly rotated normal without scale.
    let world_normal = gbuffer_normal(textureLoad(normal_tex, coord, 0));
    if dot(world_normal, world_normal) == 0.0 { textureStore(output_tex, coord, vec4<f32>(0.0)); return; }
    let normal = normalize((params.view * vec4<f32>(world_normal, 0.0)).xyz);

    // Reflect view direction.
    let view_dir = normalize(view_pos);
    let reflect_dir = reflect(view_dir, normal);

    let ray_start = view_pos;
    let ray_end = ray_start + reflect_dir * params.max_distance;

    var trace = TraceResult(false, vec2<f32>(0.0));
    if params.hiz_mip_count > 0u {
        // Both endpoints must be in front of the camera to project validly. For
        // perspective_rh, clip.w == -view_z, so w > 0 iff view_z < 0. A
        // reflection heading toward/behind the camera (a camera-facing surface
        // reflects view rays straight back) fails this and is a miss -> env
        // fallback, matching the contract that such surfaces sample the env map.
        let start_clip = params.proj * vec4<f32>(ray_start, 1.0);
        let end_clip = params.proj * vec4<f32>(ray_end, 1.0);
        if start_clip.w > 0.0 && end_clip.w > 0.0 {
            // Project, then clip the screen segment to the viewport box so the
            // DDA marches only the on-screen, well-conditioned sub-segment.
            let p0 = project_to_uv(ray_start);
            let p1 = project_to_uv(ray_end);
            let d = p1 - p0;
            let clip = clip_to_screen(p0.xy, d.xy);
            if clip.x <= clip.y {
                let q0 = p0 + d * clip.x;
                let q1 = p0 + d * clip.y;
                trace = trace_hiz(q0, q1, ray_start, normal);
            }
        }
    } else {
        trace = trace_linear(ray_start, reflect_dir, normal, dims);
    }

    if !trace.hit {
        textureStore(output_tex, coord, vec4<f32>(0.0));
        return;
    }
    let hit_uv = trace.uv;
    let sample_coord = clamp(vec2<i32>(hit_uv * vec2<f32>(dims)), vec2<i32>(0), vec2<i32>(dims) - vec2<i32>(1));
    let sample_uv = (vec2<f32>(sample_coord) + 0.5) / vec2<f32>(dims);
    let hit_depth = textureLoad(depth_tex, sample_coord, 0).r;
    let hit_world = params.inv_view * vec4<f32>(reconstruct_view_pos(sample_uv, hit_depth), 1.0);
    let previous_clip = params.prev_view_proj * hit_world;
    if previous_clip.w <= EPSILON {
        textureStore(output_tex, coord, vec4<f32>(0.0)); return;
    }
    let previous_ndc = previous_clip.xyz / previous_clip.w;
    let previous_uv = ndc_to_uv(previous_ndc.xy);
    if any(previous_uv < vec2<f32>(0.0)) || any(previous_uv >= vec2<f32>(1.0))
        || previous_ndc.z <= 0.0 || previous_ndc.z >= 1.0 {
        textureStore(output_tex, coord, vec4<f32>(0.0)); return;
    }
    let previous_coord = vec2<i32>(previous_uv * vec2<f32>(dims));
    let previous_depth = textureLoad(prev_depth_tex, previous_coord, 0).r;
    if previous_depth <= 0.0 || previous_depth >= 1.0 {
        textureStore(output_tex, coord, vec4<f32>(0.0)); return;
    }
    let previous_sample_uv = (vec2<f32>(previous_coord) + 0.5) / vec2<f32>(dims);
    let previous_world_h = params.inv_prev_view_proj * vec4<f32>(uv_to_ndc(previous_sample_uv), previous_depth, 1.0);
    if abs(previous_world_h.w) <= EPSILON {
        textureStore(output_tex, coord, vec4<f32>(0.0)); return;
    }
    let previous_world = previous_world_h.xyz / previous_world_h.w;
    if length(previous_world - hit_world.xyz) > max(params.thickness, EPSILON) {
        textureStore(output_tex, coord, vec4<f32>(0.0)); return;
    }
    let hit_color = clamp(textureLoad(hdr_tex, previous_coord, 0).rgb * params.exposure_ratio,
        vec3<f32>(0.0), vec3<f32>(HALF_MAX));
    let edge_fade = hf(1.0) - hf(smoothstep(0.8, 1.0, max(abs(hit_uv.x * 2.0 - 1.0), abs(hit_uv.y * 2.0 - 1.0))));
    let roughness_fade = hf(1.0) - hf(roughness) * hf(2.0);
    let confidence = edge_fade * clamp(roughness_fade, hf(0.0), hf(1.0));
    // Radiance is unweighted. The shared indirect evaluator applies confidence once.
    textureStore(output_tex, coord, vec4<f32>(hit_color, f32(confidence)));
}
