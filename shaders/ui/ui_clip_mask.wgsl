// ui/ui_clip_mask.wgsl -- writing a shaped clip into the stencil.
//
// A rectangular clip is a scissor rectangle and costs nothing. A shape that is
// not a rectangle has no such expression, so what lies between the shape and
// the rectangle it fits inside has to be cut per fragment, and this is the
// pass that says where: a quad over the shape's bounding box, with every
// fragment inside the shape discarded. Exterior fragments erase the stencil
// with colour writes disabled.
//
// Containment is asked here exactly as `ClipTree::contains` asks it on the
// CPU -- the same rounded corners, the same ellipse, the same two polygon fill
// rules -- so what the pointer reaches is what the screen shows. The one
// difference is the boundary: the CPU counts a point on an edge as inside,
// which settles a hit test, while a rasteriser settles a pixel by its centre.
//
// Start with a filled stencil and erase every shape exterior; one bit holds the intersection.

#import "ui_common.wgsl"

struct UIClipView {
    view: mat4x4<f32>,
}

// A shape, in canvas pixels.
struct UIClipMask {
    // Canvas-space quad bounding box: origin then size. `vs_mask` covers this.
    rect: vec4<f32>,
    // Local-space shape bounding box tested after `inverse` maps `canvas`.
    shape_rect: vec4<f32>,
    // Four horizontal/vertical corner radii; an ellipse uses the first pair.
    radii_x: vec4<f32>,
    radii_y: vec4<f32>,
    // Maps canvas pixels back into local shape space (column-major).
    inverse: mat4x4<f32>,
    // (kind, polygon point count, even-odd, first vertex).
    params: vec4<u32>,
}

@group(0) @binding(0) var<uniform> clip_view: UIClipView;
@group(0) @binding(1) var<uniform> mask: UIClipMask;
@group(0) @binding(2) var<storage, read> mask_points: array<vec2<f32>>;

const KIND_RECT: u32 = 0u;
const KIND_ROUNDED_RECT: u32 = 1u;
const KIND_ELLIPSE: u32 = 2u;
const KIND_POLYGON: u32 = 3u;

struct MaskOutput {
    @builtin(position) clip_position: vec4<f32>,
    // Where in canvas pixels this fragment is, which is the space every clip
    // shape is stated in.
    @location(0) canvas: vec2<f32>,
}

@vertex
fn vs_mask(@builtin(vertex_index) vertex_index: u32) -> MaskOutput {
    let corner = quad_corner(vertex_index);
    let position = mask.rect.xy + corner * mask.rect.zw;
    var out: MaskOutput;
    out.clip_position = clip_view.view * vec4<f32>(position, 0.0, 1.0);
    out.canvas = position;
    return out;
}

@fragment
fn fs_mask(in: MaskOutput) -> @location(0) vec4<f32> {
    if (mask_contains(in.canvas)) {
        discard;
    }
    return vec4<f32>(0.0, 0.0, 0.0, 0.0);
}

fn mask_contains(canvas_point: vec2<f32>) -> bool {
    let projected = mask.inverse * vec4<f32>(canvas_point, 0.0, 1.0);
    if (projected.w <= 0.0) {
        return false;
    }
    let point = projected.xy / projected.w;
    let kind = mask.params.x;
    if (kind >= KIND_POLYGON) {
        return polygon_contains(point);
    }
    if (kind >= KIND_ELLIPSE) {
        return ellipse_contains(point);
    }
    if (kind >= KIND_ROUNDED_RECT) {
        return rounded_rect_contains(point);
    }
    return rect_contains(point);
}

fn rect_contains(point: vec2<f32>) -> bool {
    let rect = mask.shape_rect;
    return rect.z > 0.0 && rect.w > 0.0
        && point.x >= rect.x && point.x <= rect.x + rect.z
        && point.y >= rect.y && point.y <= rect.y + rect.w;
}

fn within(point: vec2<f32>, center: vec2<f32>, radii: vec2<f32>) -> bool {
    let delta = (point - center) / radii;
    return dot(delta, delta) <= 1.0;
}

// Inside the rectangle, and inside the arc of whichever corner claims the
// point. A corner only claims points inside its own rectangle, so the straight
// stretches of every edge never consult an arc at all.
fn rounded_rect_contains(point: vec2<f32>) -> bool {
    if (!rect_contains(point)) {
        return false;
    }
    let rect = mask.shape_rect;
    let rx = mask.radii_x;
    let ry = mask.radii_y;
    let right = rect.x + rect.z;
    let bottom = rect.y + rect.w;
    if (point.x < rect.x + rx.x && point.y < rect.y + ry.x) {
        return within(point, vec2<f32>(rect.x + rx.x, rect.y + ry.x), vec2<f32>(rx.x, ry.x));
    }
    if (point.x > right - rx.y && point.y < rect.y + ry.y) {
        return within(point, vec2<f32>(right - rx.y, rect.y + ry.y), vec2<f32>(rx.y, ry.y));
    }
    if (point.x > right - rx.z && point.y > bottom - ry.z) {
        return within(point, vec2<f32>(right - rx.z, bottom - ry.z), vec2<f32>(rx.z, ry.z));
    }
    if (point.x < rect.x + rx.w && point.y > bottom - ry.w) {
        return within(point, vec2<f32>(rect.x + rx.w, bottom - ry.w), vec2<f32>(rx.w, ry.w));
    }
    return true;
}

fn ellipse_contains(point: vec2<f32>) -> bool {
    let radii = vec2<f32>(mask.radii_x.x, mask.radii_y.x);
    if (radii.x <= 0.0 || radii.y <= 0.0) {
        return false;
    }
    let center = mask.shape_rect.xy + mask.shape_rect.zw * 0.5;
    let offset = (point - center) / radii;
    return dot(offset, offset) <= 1.0;
}

fn mask_point(index: u32) -> vec2<f32> {
    return mask_points[mask.params.w + index];
}

// Cast a ray to the right and count the edges it crosses. Counting them is the
// even-odd rule; adding up which way each was crossed is the nonzero rule, so
// both answers come out of the one walk around the outline.
fn polygon_contains(point: vec2<f32>) -> bool {
    let count = u32(mask.params.y);
    if (count < 3u) {
        return false;
    }
    var crossings = 0u;
    var winding = 0;
    for (var index = 0u; index < count; index = index + 1u) {
        let start = mask_point(index);
        var following = index + 1u;
        if (following == count) {
            following = 0u;
        }
        let end = mask_point(following);
        // Each edge is half open in y, so a vertex is counted by exactly one of
        // the two edges that meet there.
        if ((start.y <= point.y) == (end.y <= point.y)) {
            continue;
        }
        if (start.x + (point.y - start.y) / (end.y - start.y) * (end.x - start.x) > point.x) {
            crossings = crossings + 1u;
            if (end.y > start.y) {
                winding = winding + 1;
            } else {
                winding = winding - 1;
            }
        }
    }
    if (mask.params.z != 0u) {
        return (crossings & 1u) == 1u;
    }
    return winding != 0;
}

// Putting the stencil back the way it was found.
//
// The marks a chain leaves behind are only meant for the batches drawn under
// it, so they are wiped before the next batch is drawn. The scissor is still
// the chain's own bounding rectangle at this point, and every mark was made
// inside it, so a quad over the whole of what is left writable covers exactly
// what has to be undone.
@vertex
fn vs_reset(@builtin(vertex_index) vertex_index: u32) -> @builtin(position) vec4<f32> {
    let corner = quad_corner(vertex_index);
    return vec4<f32>(corner * 2.0 - vec2<f32>(1.0, 1.0), 0.0, 1.0);
}

@fragment
fn fs_reset() -> @location(0) vec4<f32> {
    return vec4<f32>(0.0, 0.0, 0.0, 0.0);
}
