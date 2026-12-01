// ui/ui_common.wgsl - Shared UI quad geometry, rounded-rect SDF, and target encode helpers
#import "../common/color.wgsl"

fn encode_target(color: vec4<f32>) -> vec4<f32> {
#ifdef TARGET_NEEDS_SRGB_ENCODE
    return vec4<f32>(
        linear_to_srgb(color.rgb),
        color.a,
    );
#else
    return color;
#endif
}

// Unit quad corner expansion as two triangles over six vertices.
fn quad_corner(vertex_index: u32) -> vec2<f32> {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 1.0),
    );
    return corners[vertex_index % 6u];
}

// Pick the corner radius for the quadrant a centred point falls in.
// radii = [top_left, top_right, bottom_right, bottom_left]; +x right, +y down.
fn radius_for_point(centered: vec2<f32>, radii: vec4<f32>) -> f32 {
    let top = centered.y < 0.0;
    let left_col = select(radii.w, radii.x, top);
    let right_col = select(radii.z, radii.y, top);
    return select(right_col, left_col, centered.x < 0.0);
}

// Signed distance to a rounded rect of `size` with per-corner radii, evaluated
// at local point `p` (0..size); negative inside.
//
// The `min(max(q.x, q.y), 0.0)` term carries the interior distance. Without it
// the function returns `-r` everywhere inside, which is a constant `0.0` for a
// square-cornered rect: `fwidth` then vanishes on fully-interior quads and the
// edge `smoothstep` degenerates to an undefined `edge0 == edge1` evaluation.
fn sdf_rounded_rect(p: vec2<f32>, size: vec2<f32>, radii: vec4<f32>) -> f32 {
    let half = max(size * 0.5, vec2<f32>(0.0));
    let centered = p - half;
    var r = radius_for_point(centered, radii);
    r = clamp(r, 0.0, min(half.x, half.y));
    let q = abs(centered) - half + vec2<f32>(r);
    return min(max(q.x, q.y), 0.0) + length(max(q, vec2<f32>(0.0))) - r;
}
