// Ribbon expansion: every vertex of a line or trail ribbon, built from the
// line's points and the camera of the view drawing it.
//
// A ribbon is a strip of sections, one per point and a fan of them at each
// rounded corner. Each pair of neighbouring sections is a quad of six
// vertices; a rounded line adds a fan of triangles at each end. The maths
// follows the CPU reference generator of the line ribbon tests in
// acacia-rendering3d-shader-aot step for step.

struct LineParams {
    transform_z: vec3<f32>,
    total_length: f32,
    point_count: u32,
    corner_vertices: u32,
    end_cap_vertices: u32,
    flags: u32,
};

// Each point is nine floats: position, width, colour and its distance from
// the first point along the line.
struct LineData {
    params: LineParams,
    points: array<f32>,
};

struct RibbonVertex {
    position: vec3<f32>,
    uv: vec2<f32>,
    color: vec4<f32>,
};

struct RibbonSection {
    center: vec3<f32>,
    side: vec3<f32>,
    width: f32,
    color: vec4<f32>,
    u: f32,
};

const RIBBON_PI: f32 = 3.14159265358979;
const RIBBON_POINT_FLOATS: u32 = 9u;
const RIBBON_TRANSFORM_Z: u32 = 1u;
const RIBBON_TEXTURE_SHIFT: u32 = 1u;
const RIBBON_TILE: u32 = 1u;
const RIBBON_DISTRIBUTE: u32 = 2u;
const RIBBON_CLOSED: u32 = 8u;
// Bit k says whether vertex k of a quad sits on the later of its two
// sections, and whether it sits on the right edge: the triangles
// (left, right, next left) and (next left, right, next right).
const RIBBON_QUAD_NEXT: u32 = 44u;
const RIBBON_QUAD_RIGHT: u32 = 50u;

@group(1) @binding(0)
var<storage, read> ribbon: LineData;

fn ribbon_normalize_or_zero(v: vec3<f32>) -> vec3<f32> {
    let length_squared = dot(v, v);
    if (length_squared > 0.0) {
        return v * (1.0 / sqrt(length_squared));
    }
    return vec3<f32>(0.0);
}

fn ribbon_is_zero(v: vec3<f32>) -> bool {
    return all(v == vec3<f32>(0.0));
}

fn ribbon_safe_tangent(tangent: vec3<f32>) -> vec3<f32> {
    let normalized = ribbon_normalize_or_zero(tangent);
    if (ribbon_is_zero(normalized)) {
        return vec3<f32>(1.0, 0.0, 0.0);
    }
    return normalized;
}

fn ribbon_fallback_side(tangent: vec3<f32>) -> vec3<f32> {
    var axis = vec3<f32>(1.0, 0.0, 0.0);
    if (abs(tangent.y) < 0.99) {
        axis = vec3<f32>(0.0, 1.0, 0.0);
    }
    return ribbon_normalize_or_zero(cross(tangent, axis));
}

fn ribbon_position(index: u32) -> vec3<f32> {
    let base = index * RIBBON_POINT_FLOATS;
    return vec3<f32>(ribbon.points[base], ribbon.points[base + 1u], ribbon.points[base + 2u]);
}

fn ribbon_width(index: u32) -> f32 {
    return ribbon.points[index * RIBBON_POINT_FLOATS + 3u];
}

fn ribbon_color(index: u32) -> vec4<f32> {
    let base = index * RIBBON_POINT_FLOATS + 4u;
    return vec4<f32>(
        ribbon.points[base],
        ribbon.points[base + 1u],
        ribbon.points[base + 2u],
        ribbon.points[base + 3u],
    );
}

fn ribbon_travelled(index: u32) -> f32 {
    return ribbon.points[index * RIBBON_POINT_FLOATS + 8u];
}

fn ribbon_closed() -> bool {
    return (ribbon.params.flags & RIBBON_CLOSED) != 0u;
}

// The direction of the segment that leaves point `index`.
fn ribbon_tangent(index: u32) -> vec3<f32> {
    let next = (index + 1u) % ribbon.params.point_count;
    return ribbon_safe_tangent(ribbon_position(next) - ribbon_position(index));
}

// The unit vector across the ribbon at `center` for a segment along
// `tangent`: square to the view direction, or to the entity's Z axis.
fn ribbon_side(tangent: vec3<f32>, center: vec3<f32>, camera: vec3<f32>) -> vec3<f32> {
    let along = ribbon_safe_tangent(tangent);
    var reference = ribbon_normalize_or_zero(camera - center);
    if ((ribbon.params.flags & RIBBON_TRANSFORM_Z) != 0u) {
        reference = ribbon_normalize_or_zero(ribbon.params.transform_z);
    }
    let side = ribbon_normalize_or_zero(cross(along, reference));
    if (ribbon_is_zero(side)) {
        return ribbon_fallback_side(along);
    }
    return side;
}

fn ribbon_interpolate_side(incoming: vec3<f32>, outgoing: vec3<f32>, t: f32) -> vec3<f32> {
    let incoming_unit = ribbon_normalize_or_zero(incoming);
    let outgoing_unit = ribbon_normalize_or_zero(outgoing);
    let cosine = clamp(dot(incoming_unit, outgoing_unit), -1.0, 1.0);
    if (cosine > 0.9995) {
        return ribbon_normalize_or_zero(incoming_unit * (1.0 - t) + outgoing_unit * t);
    }
    if (cosine < -0.9995) {
        let axis = ribbon_fallback_side(incoming_unit);
        let angle = RIBBON_PI * t;
        return ribbon_normalize_or_zero(incoming_unit * cos(angle) + axis * sin(angle));
    }
    let angle = acos(cosine);
    let denominator = sin(angle);
    let incoming_weight = sin((1.0 - t) * angle) / denominator;
    let outgoing_weight = sin(t * angle) / denominator;
    return ribbon_normalize_or_zero(incoming_unit * incoming_weight + outgoing_unit * outgoing_weight);
}

fn ribbon_texture_u(travelled: f32, index: u32, segments: u32) -> f32 {
    let mode = (ribbon.params.flags >> RIBBON_TEXTURE_SHIFT) & 3u;
    if (mode == RIBBON_TILE) {
        return travelled;
    }
    if (mode == RIBBON_DISTRIBUTE) {
        return f32(index) / f32(max(segments, 1u));
    }
    if (ribbon.params.total_length > 0.0) {
        return travelled / ribbon.params.total_length;
    }
    return 0.0;
}

// Sections at each corner: one halfway between the two segments' sides, or
// a fan of `corner_vertices + 2` turning from one to the other.
fn ribbon_fan() -> u32 {
    let corners = ribbon.params.corner_vertices;
    if (corners == 0u) {
        return 1u;
    }
    return corners + 2u;
}

fn ribbon_section_count() -> u32 {
    let count = ribbon.params.point_count;
    if (ribbon_closed()) {
        return 1u + count * ribbon_fan();
    }
    return 2u + (count - 2u) * ribbon_fan();
}

fn ribbon_corner_side(incoming: vec3<f32>, outgoing: vec3<f32>, fan_step: u32) -> vec3<f32> {
    let corners = ribbon.params.corner_vertices;
    if (corners == 0u) {
        return ribbon_interpolate_side(incoming, outgoing, 0.5);
    }
    return ribbon_interpolate_side(incoming, outgoing, f32(fan_step) / f32(corners + 1u));
}

fn ribbon_point_section(joint: u32, side: vec3<f32>, u: f32) -> RibbonSection {
    return RibbonSection(ribbon_position(joint), side, ribbon_width(joint), ribbon_color(joint), u);
}

fn ribbon_closed_section(section: u32, camera: vec3<f32>) -> RibbonSection {
    let count = ribbon.params.point_count;
    if (section == 0u) {
        let center = ribbon_position(0u);
        let outgoing = ribbon_side(ribbon_tangent(0u), center, camera);
        var side = outgoing;
        if (ribbon.params.corner_vertices == 0u) {
            let incoming = ribbon_side(ribbon_tangent(count - 1u), center, camera);
            side = ribbon_interpolate_side(incoming, outgoing, 0.5);
        }
        return ribbon_point_section(0u, side, ribbon_texture_u(0.0, 0u, count));
    }
    // Corners run 1..=count; the last one is the first point again, closing
    // the loop at the line's full length.
    let fan = ribbon_fan();
    let corner = (section - 1u) / fan + 1u;
    let joint = corner % count;
    let center = ribbon_position(joint);
    var travelled = ribbon.params.total_length;
    if (corner < count) {
        travelled = ribbon_travelled(corner);
    }
    let side = ribbon_corner_side(
        ribbon_side(ribbon_tangent(corner - 1u), center, camera),
        ribbon_side(ribbon_tangent(joint), center, camera),
        (section - 1u) % fan,
    );
    return ribbon_point_section(joint, side, ribbon_texture_u(travelled, corner, count));
}

fn ribbon_section(section: u32, camera: vec3<f32>) -> RibbonSection {
    if (ribbon_closed()) {
        return ribbon_closed_section(section, camera);
    }
    let last = ribbon.params.point_count - 1u;
    if (section == 0u) {
        let side = ribbon_side(ribbon_tangent(0u), ribbon_position(0u), camera);
        return ribbon_point_section(0u, side, ribbon_texture_u(ribbon_travelled(0u), 0u, last));
    }
    if (section == ribbon_section_count() - 1u) {
        let side = ribbon_side(ribbon_tangent(last - 1u), ribbon_position(last), camera);
        return ribbon_point_section(last, side, ribbon_texture_u(ribbon_travelled(last), last, last));
    }
    let fan = ribbon_fan();
    let joint = (section - 1u) / fan + 1u;
    let center = ribbon_position(joint);
    let side = ribbon_corner_side(
        ribbon_side(ribbon_tangent(joint - 1u), center, camera),
        ribbon_side(ribbon_tangent(joint), center, camera),
        (section - 1u) % fan,
    );
    return ribbon_point_section(joint, side, ribbon_texture_u(ribbon_travelled(joint), joint, last));
}

// Vertex `vertex_index` of the ribbon's triangle list: the quads between
// sections first, then the start cap's fan, then the end cap's.
fn ribbon_vertex(vertex_index: u32, camera: vec3<f32>) -> RibbonVertex {
    let body = 6u * (ribbon_section_count() - 1u);
    if (vertex_index < body) {
        let quad_corner = vertex_index % 6u;
        let section = ribbon_section(
            vertex_index / 6u + ((RIBBON_QUAD_NEXT >> quad_corner) & 1u),
            camera,
        );
        let offset = section.side * section.width * 0.5;
        if (((RIBBON_QUAD_RIGHT >> quad_corner) & 1u) != 0u) {
            return RibbonVertex(section.center - offset, vec2<f32>(section.u, 1.0), section.color);
        }
        return RibbonVertex(section.center + offset, vec2<f32>(section.u, 0.0), section.color);
    }

    // A cap is a half disc of `end_cap_vertices + 1` triangles around the
    // end section's centre, bulging away from the line.
    let segments = ribbon.params.end_cap_vertices + 1u;
    let cap_vertex = vertex_index - body;
    let start_cap = cap_vertex < 3u * segments;
    var fan_vertex = cap_vertex;
    var end_section = 0u;
    var direction = -ribbon_safe_tangent(ribbon_tangent(0u));
    if (!start_cap) {
        fan_vertex = cap_vertex - 3u * segments;
        end_section = ribbon_section_count() - 1u;
        direction = ribbon_safe_tangent(ribbon_tangent(ribbon.params.point_count - 2u));
    }
    let section = ribbon_section(end_section, camera);
    let triangle_corner = fan_vertex % 3u;
    if (triangle_corner == 0u) {
        return RibbonVertex(section.center, vec2<f32>(section.u, 0.5), section.color);
    }
    // The start cap winds each triangle the other way round.
    let arc_step = fan_vertex / 3u + select(0u, 1u, (triangle_corner == 1u) == start_cap);
    let angle = RIBBON_PI * f32(arc_step) / f32(segments);
    let radial = section.side * cos(angle) + direction * sin(angle);
    return RibbonVertex(
        section.center + radial * section.width * 0.5,
        vec2<f32>(section.u, (1.0 - cos(angle)) * 0.5),
        section.color,
    );
}
