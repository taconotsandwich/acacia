// light2d/shadow2d.wgsl — Build the 1D-per-light shadow map.
//
// For each (angle, light) pair, cast a ray from the light position along that
// angle and record the nearest occluder-edge intersection distance into the
// (256 × 16) `r32float` shadow texture. The fragment shader samples this in
// the point-light branch to test fragment occlusion.
//
// Bindings:
//   @group(0) @binding(0) — light positions+radii (storage, read)
//   @group(0) @binding(1) — flat edge list (storage, read)
//   @group(0) @binding(2) — per-light (start, count) ranges (storage, read)
//   @group(0) @binding(3) — shadow_map_2d (storage texture, R32Float, write)

const SHADOW_ANGLE_SAMPLES: u32 = 256u;
const SHADOW_LIGHT_SLOTS:   u32 = 16u;
const TAU: f32 = 6.28318530718;

@group(0) @binding(0) var<storage, read> light_positions: array<vec4<f32>, 16>;
@group(0) @binding(1) var<storage, read> edges:           array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> light_ranges:    array<vec4<u32>, 16>;
@group(0) @binding(3) var shadow_map: texture_storage_2d<r32float, write>;

@compute @workgroup_size(32, 1, 1)
fn cs_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let angle_idx = gid.x;
    let light_idx = gid.y;
    if (angle_idx >= SHADOW_ANGLE_SAMPLES || light_idx >= SHADOW_LIGHT_SLOTS) {
        return;
    }

    let light = light_positions[light_idx];
    let light_pos = light.xy;
    let light_radius = light.w;

    // A radius of zero means this slot is unused (no light at this row).
    // Write the radius (0) so the fragment-shader compare reads "occluded
    // everywhere", which is the correct safe behaviour for an inactive slot
    // (no point light should be sampling this row anyway because its
    // spot_angles[1] would be -1).
    if (light_radius <= 0.0) {
        textureStore(
            shadow_map,
            vec2<i32>(i32(angle_idx), i32(light_idx)),
            vec4<f32>(0.0, 0.0, 0.0, 0.0),
        );
        return;
    }

    let angle = TAU * f32(angle_idx) / f32(SHADOW_ANGLE_SAMPLES);
    let dir = vec2<f32>(cos(angle), sin(angle));

    let range = light_ranges[light_idx];
    let edge_start = range.x;
    let edge_count = range.y;

    var nearest: f32 = light_radius;

    for (var i: u32 = 0u; i < edge_count; i = i + 1u) {
        let edge = edges[edge_start + i];
        let p1 = edge.xy;
        let p2 = edge.zw;

        // Parametric ray-segment intersection in 2D.
        //   ray:     R(t) = light_pos + t * dir,           t >= 0
        //   segment: S(s) = p1 + s * (p2 - p1),            0 <= s <= 1
        //
        //   light_pos + t*dir = p1 + s*(p2-p1)
        //
        // Solve via cross products:
        //   v1 = light_pos - p1
        //   v2 = p2 - p1
        //   v3 = vec2(-dir.y, dir.x)   (perpendicular to dir)
        //   denom = dot(v2, v3)
        //   t = (v2.x * v1.y - v2.y * v1.x) / denom        (= cross(v1, v2) / denom)
        //   s = dot(v1, v3) / denom
        let v1 = light_pos - p1;
        let v2 = p2 - p1;
        let v3 = vec2<f32>(-dir.y, dir.x);

        let denom = dot(v2, v3);
        // Skip near-parallel edges (denom ≈ 0).
        if (abs(denom) < 1e-6) {
            continue;
        }

        let t = (v2.x * v1.y - v2.y * v1.x) / denom;
        let s = dot(v1, v3) / denom;

        if (t >= 0.0 && t < nearest && s >= 0.0 && s <= 1.0) {
            nearest = t;
        }
    }

    textureStore(
        shadow_map,
        vec2<i32>(i32(angle_idx), i32(light_idx)),
        vec4<f32>(nearest, 0.0, 0.0, 0.0),
    );
}
