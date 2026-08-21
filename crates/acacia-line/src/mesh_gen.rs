use glam::Vec3;

use crate::types::{LineAlignment, TextureMode};

/// A single ribbon mesh vertex with position, normal, UV, and color.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct RibbonVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub color: [f32; 4],
}

/// Linearly interpolate between two RGBA colors.
fn lerp_color(a: &[f32; 4], b: &[f32; 4], t: f32) -> [f32; 4] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
        a[3] + (b[3] - a[3]) * t,
    ]
}

const MAX_ROUND_SUBDIVISIONS: u32 = 64;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RibbonOptions {
    pub corner_vertices: u32,
    pub end_cap_vertices: u32,
    pub closed: bool,
}

#[derive(Debug, Clone, Copy)]
struct RibbonSection {
    center: Vec3,
    side: Vec3,
    width: f32,
    color: [f32; 4],
    u: f32,
}

/// Generate a camera-facing ribbon mesh from an ordered list of points.
///
/// Returns `(vertices, indices)`. Requires at least 2 points; returns empty
/// vecs otherwise.
///
/// # Arguments
///
/// * `points` - Ordered polyline points in world space.
/// * `widths` - Per-point width. Must have the same length as `points`.
/// * `colors` - Per-point RGBA color. Must have the same length as `points`.
/// * `camera_pos` - World-space camera position (used for View alignment).
/// * `transform_z_axis` - Entity local Z axis transformed into world space
///   (used for TransformZ alignment).
/// * `alignment` - How the ribbon faces the camera.
/// * `texture_mode` - How UV.x coordinates are generated.
pub fn generate_ribbon(
    points: &[Vec3],
    widths: &[f32],
    colors: &[[f32; 4]],
    camera_pos: Vec3,
    transform_z_axis: Vec3,
    alignment: LineAlignment,
    texture_mode: TextureMode,
) -> (Vec<RibbonVertex>, Vec<u32>) {
    generate_ribbon_with_options(
        points,
        widths,
        colors,
        camera_pos,
        transform_z_axis,
        alignment,
        texture_mode,
        RibbonOptions::default(),
    )
}

#[allow(clippy::too_many_arguments)]
pub fn generate_ribbon_with_options(
    points: &[Vec3],
    widths: &[f32],
    colors: &[[f32; 4]],
    camera_pos: Vec3,
    transform_z_axis: Vec3,
    alignment: LineAlignment,
    texture_mode: TextureMode,
    options: RibbonOptions,
) -> (Vec<RibbonVertex>, Vec<u32>) {
    let n = points.len();
    if n < 2 {
        return (Vec::new(), Vec::new());
    }

    debug_assert_eq!(widths.len(), n, "widths must match points length");
    debug_assert_eq!(colors.len(), n, "colors must match points length");

    let closed = options.closed && n > 2;
    let tangents = segment_tangents(points, closed);
    let (cumulative, total_length) = cumulative_lengths(points, closed);
    let corner_vertices = options.corner_vertices.min(MAX_ROUND_SUBDIVISIONS);
    let mut sections = Vec::with_capacity(n * (corner_vertices as usize + 2));

    if closed {
        build_closed_sections(
            &mut sections,
            points,
            widths,
            colors,
            &tangents,
            &cumulative,
            total_length,
            camera_pos,
            transform_z_axis,
            alignment,
            texture_mode,
            corner_vertices,
        );
    } else {
        build_open_sections(
            &mut sections,
            points,
            widths,
            colors,
            &tangents,
            &cumulative,
            total_length,
            camera_pos,
            transform_z_axis,
            alignment,
            texture_mode,
            corner_vertices,
        );
    }

    let mut vertices = Vec::with_capacity(sections.len() * 2);
    for section in &sections {
        append_section(&mut vertices, *section);
    }
    let mut indices = connect_sections(sections.len());

    let end_cap_vertices = options.end_cap_vertices.min(MAX_ROUND_SUBDIVISIONS);
    if !closed && end_cap_vertices > 0 {
        append_round_cap(
            &mut vertices,
            &mut indices,
            sections[0],
            tangents[0],
            true,
            end_cap_vertices,
        );
        append_round_cap(
            &mut vertices,
            &mut indices,
            sections[sections.len() - 1],
            tangents[tangents.len() - 1],
            false,
            end_cap_vertices,
        );
    }

    (vertices, indices)
}

#[allow(clippy::too_many_arguments)]
fn build_open_sections(
    sections: &mut Vec<RibbonSection>,
    points: &[Vec3],
    widths: &[f32],
    colors: &[[f32; 4]],
    tangents: &[Vec3],
    cumulative: &[f32],
    total_length: f32,
    camera_pos: Vec3,
    transform_z_axis: Vec3,
    alignment: LineAlignment,
    texture_mode: TextureMode,
    corner_vertices: u32,
) {
    let segment_count = points.len() - 1;
    let first_side = side_for(
        tangents[0],
        points[0],
        camera_pos,
        transform_z_axis,
        alignment,
    );
    sections.push(section_at(
        points[0],
        first_side,
        widths[0],
        colors[0],
        texture_u(texture_mode, cumulative[0], total_length, 0, segment_count),
    ));

    for index in 1..points.len() - 1 {
        let incoming = side_for(
            tangents[index - 1],
            points[index],
            camera_pos,
            transform_z_axis,
            alignment,
        );
        let outgoing = side_for(
            tangents[index],
            points[index],
            camera_pos,
            transform_z_axis,
            alignment,
        );
        append_corner_sections(
            sections,
            points[index],
            incoming,
            outgoing,
            widths[index],
            colors[index],
            texture_u(
                texture_mode,
                cumulative[index],
                total_length,
                index,
                segment_count,
            ),
            corner_vertices,
        );
    }

    let last = points.len() - 1;
    let last_side = side_for(
        tangents[tangents.len() - 1],
        points[last],
        camera_pos,
        transform_z_axis,
        alignment,
    );
    sections.push(section_at(
        points[last],
        last_side,
        widths[last],
        colors[last],
        texture_u(
            texture_mode,
            cumulative[last],
            total_length,
            last,
            segment_count,
        ),
    ));
}

#[allow(clippy::too_many_arguments)]
fn build_closed_sections(
    sections: &mut Vec<RibbonSection>,
    points: &[Vec3],
    widths: &[f32],
    colors: &[[f32; 4]],
    tangents: &[Vec3],
    cumulative: &[f32],
    total_length: f32,
    camera_pos: Vec3,
    transform_z_axis: Vec3,
    alignment: LineAlignment,
    texture_mode: TextureMode,
    corner_vertices: u32,
) {
    let segment_count = points.len();
    let first_incoming = side_for(
        tangents[tangents.len() - 1],
        points[0],
        camera_pos,
        transform_z_axis,
        alignment,
    );
    let first_outgoing = side_for(
        tangents[0],
        points[0],
        camera_pos,
        transform_z_axis,
        alignment,
    );
    let initial_side = if corner_vertices == 0 {
        interpolate_side(first_incoming, first_outgoing, 0.5)
    } else {
        first_outgoing
    };
    sections.push(section_at(
        points[0],
        initial_side,
        widths[0],
        colors[0],
        texture_u(texture_mode, 0.0, total_length, 0, segment_count),
    ));

    for index in 1..points.len() {
        let incoming = side_for(
            tangents[index - 1],
            points[index],
            camera_pos,
            transform_z_axis,
            alignment,
        );
        let outgoing = side_for(
            tangents[index],
            points[index],
            camera_pos,
            transform_z_axis,
            alignment,
        );
        append_corner_sections(
            sections,
            points[index],
            incoming,
            outgoing,
            widths[index],
            colors[index],
            texture_u(
                texture_mode,
                cumulative[index],
                total_length,
                index,
                segment_count,
            ),
            corner_vertices,
        );
    }

    append_corner_sections(
        sections,
        points[0],
        first_incoming,
        first_outgoing,
        widths[0],
        colors[0],
        texture_u(
            texture_mode,
            total_length,
            total_length,
            segment_count,
            segment_count,
        ),
        corner_vertices,
    );
}

#[allow(clippy::too_many_arguments)]
fn append_corner_sections(
    sections: &mut Vec<RibbonSection>,
    center: Vec3,
    incoming: Vec3,
    outgoing: Vec3,
    width: f32,
    color: [f32; 4],
    u: f32,
    corner_vertices: u32,
) {
    if corner_vertices == 0 {
        sections.push(section_at(
            center,
            interpolate_side(incoming, outgoing, 0.5),
            width,
            color,
            u,
        ));
        return;
    }

    let steps = corner_vertices + 1;
    for step in 0..=steps {
        sections.push(section_at(
            center,
            interpolate_side(incoming, outgoing, step as f32 / steps as f32),
            width,
            color,
            u,
        ));
    }
}

fn section_at(center: Vec3, side: Vec3, width: f32, color: [f32; 4], u: f32) -> RibbonSection {
    RibbonSection {
        center,
        side,
        width: width.max(0.0),
        color,
        u,
    }
}

fn append_section(vertices: &mut Vec<RibbonVertex>, section: RibbonSection) {
    let offset = section.side * section.width * 0.5;
    vertices.push(RibbonVertex {
        position: (section.center + offset).into(),
        normal: section.side.into(),
        uv: [section.u, 0.0],
        color: section.color,
    });
    vertices.push(RibbonVertex {
        position: (section.center - offset).into(),
        normal: section.side.into(),
        uv: [section.u, 1.0],
        color: section.color,
    });
}

fn connect_sections(section_count: usize) -> Vec<u32> {
    let mut indices = Vec::with_capacity(section_count.saturating_sub(1) * 6);
    for section in 0..section_count.saturating_sub(1) {
        let current = (section * 2) as u32;
        let next = current + 2;
        indices.extend_from_slice(&[current, current + 1, next, next, current + 1, next + 1]);
    }
    indices
}

fn append_round_cap(
    vertices: &mut Vec<RibbonVertex>,
    indices: &mut Vec<u32>,
    section: RibbonSection,
    tangent: Vec3,
    start: bool,
    subdivisions: u32,
) {
    let center_index = vertices.len() as u32;
    vertices.push(RibbonVertex {
        position: section.center.into(),
        normal: section.side.into(),
        uv: [section.u, 0.5],
        color: section.color,
    });

    let tangent = safe_tangent(tangent);
    let direction = if start { -tangent } else { tangent };
    let segments = subdivisions + 1;
    for step in 0..=segments {
        let angle = std::f32::consts::PI * step as f32 / segments as f32;
        let radial = section.side * angle.cos() + direction * angle.sin();
        vertices.push(RibbonVertex {
            position: (section.center + radial * section.width * 0.5).into(),
            normal: radial.into(),
            uv: [section.u, (1.0 - angle.cos()) * 0.5],
            color: section.color,
        });
    }

    let arc_start = center_index + 1;
    for segment in 0..segments {
        let current = arc_start + segment;
        if start {
            indices.extend_from_slice(&[center_index, current + 1, current]);
        } else {
            indices.extend_from_slice(&[center_index, current, current + 1]);
        }
    }
}

fn segment_tangents(points: &[Vec3], closed: bool) -> Vec<Vec3> {
    let segment_count = if closed {
        points.len()
    } else {
        points.len() - 1
    };
    (0..segment_count)
        .map(|index| {
            let next = (index + 1) % points.len();
            safe_tangent(points[next] - points[index])
        })
        .collect()
}

fn cumulative_lengths(points: &[Vec3], closed: bool) -> (Vec<f32>, f32) {
    let mut cumulative = vec![0.0; points.len()];
    for index in 1..points.len() {
        cumulative[index] = cumulative[index - 1] + points[index].distance(points[index - 1]);
    }
    let mut total = cumulative[points.len() - 1];
    if closed {
        total += points[points.len() - 1].distance(points[0]);
    }
    (cumulative, total)
}

fn texture_u(
    mode: TextureMode,
    distance: f32,
    total_length: f32,
    point_index: usize,
    segment_count: usize,
) -> f32 {
    match mode {
        TextureMode::Stretch => {
            if total_length > 0.0 {
                distance / total_length
            } else {
                0.0
            }
        }
        TextureMode::Tile => distance,
        TextureMode::DistributePerSegment => point_index as f32 / segment_count.max(1) as f32,
    }
}

fn side_for(
    tangent: Vec3,
    point: Vec3,
    camera_pos: Vec3,
    transform_z_axis: Vec3,
    alignment: LineAlignment,
) -> Vec3 {
    let tangent = safe_tangent(tangent);
    let reference = match alignment {
        LineAlignment::View => (camera_pos - point).normalize_or_zero(),
        LineAlignment::TransformZ => transform_z_axis.normalize_or_zero(),
    };
    let side = tangent.cross(reference).normalize_or_zero();
    if side != Vec3::ZERO {
        side
    } else {
        fallback_side(tangent)
    }
}

fn safe_tangent(tangent: Vec3) -> Vec3 {
    let normalized = tangent.normalize_or_zero();
    if normalized == Vec3::ZERO {
        Vec3::X
    } else {
        normalized
    }
}

fn fallback_side(tangent: Vec3) -> Vec3 {
    let axis = if tangent.dot(Vec3::Y).abs() < 0.99 {
        Vec3::Y
    } else {
        Vec3::X
    };
    tangent.cross(axis).normalize_or_zero()
}

fn interpolate_side(incoming: Vec3, outgoing: Vec3, t: f32) -> Vec3 {
    let from = incoming.normalize_or_zero();
    let to = outgoing.normalize_or_zero();
    let dot = from.dot(to).clamp(-1.0, 1.0);
    if dot > 0.9995 {
        return from.lerp(to, t).normalize_or_zero();
    }
    if dot < -0.9995 {
        let axis = fallback_side(from);
        let angle = std::f32::consts::PI * t;
        return (from * angle.cos() + axis * angle.sin()).normalize_or_zero();
    }

    let angle = dot.acos();
    let denominator = angle.sin();
    let from_weight = ((1.0 - t) * angle).sin() / denominator;
    let to_weight = (t * angle).sin() / denominator;
    (from * from_weight + to * to_weight).normalize_or_zero()
}

/// Build per-point widths by interpolating from start_width to end_width
/// along the cumulative length of the polyline.
pub fn interpolate_widths(points: &[Vec3], start_width: f32, end_width: f32) -> Vec<f32> {
    let n = points.len();
    if n == 0 {
        return Vec::new();
    }
    if n == 1 {
        return vec![start_width];
    }

    let mut cumulative = vec![0.0f32; n];
    for i in 1..n {
        cumulative[i] = cumulative[i - 1] + points[i].distance(points[i - 1]);
    }
    let total = cumulative[n - 1];

    (0..n)
        .map(|i| {
            let t = if total > 0.0 {
                cumulative[i] / total
            } else {
                0.0
            };
            start_width + (end_width - start_width) * t
        })
        .collect()
}

/// Build per-point colors by interpolating from start_color to end_color
/// along the cumulative length of the polyline.
pub fn interpolate_colors(
    points: &[Vec3],
    start_color: &[f32; 4],
    end_color: &[f32; 4],
) -> Vec<[f32; 4]> {
    let n = points.len();
    if n == 0 {
        return Vec::new();
    }
    if n == 1 {
        return vec![*start_color];
    }

    let mut cumulative = vec![0.0f32; n];
    for i in 1..n {
        cumulative[i] = cumulative[i - 1] + points[i].distance(points[i - 1]);
    }
    let total = cumulative[n - 1];

    (0..n)
        .map(|i| {
            let t = if total > 0.0 {
                cumulative[i] / total
            } else {
                0.0
            };
            lerp_color(start_color, end_color, t)
        })
        .collect()
}

#[cfg(test)]
#[path = "tests/mesh_gen/mod.rs"]
mod tests;
