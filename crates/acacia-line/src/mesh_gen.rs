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
    let n = points.len();
    if n < 2 {
        return (Vec::new(), Vec::new());
    }

    debug_assert_eq!(widths.len(), n, "widths must match points length");
    debug_assert_eq!(colors.len(), n, "colors must match points length");

    // --- Compute cumulative segment lengths ---
    let mut cumulative = vec![0.0f32; n];
    for i in 1..n {
        cumulative[i] = cumulative[i - 1] + points[i].distance(points[i - 1]);
    }
    let total_length = cumulative[n - 1];

    // --- Compute tangents (central difference, forward/backward at endpoints) ---
    let mut tangents = vec![Vec3::ZERO; n];
    tangents[0] = (points[1] - points[0]).normalize_or_zero();
    tangents[n - 1] = (points[n - 1] - points[n - 2]).normalize_or_zero();
    for i in 1..(n - 1) {
        tangents[i] = (points[i + 1] - points[i - 1]).normalize_or_zero();
    }

    // --- Generate vertices ---
    let mut vertices = Vec::with_capacity(n * 2);

    for i in 0..n {
        let tangent = tangents[i];
        let width = widths[i].max(0.0);
        let color = colors[i];

        // Compute normal based on alignment
        let normal = match alignment {
            LineAlignment::View => {
                let view_dir = (camera_pos - points[i]).normalize_or_zero();
                tangent.cross(view_dir).normalize_or_zero()
            }
            LineAlignment::TransformZ => tangent
                .cross(transform_z_axis.normalize_or_zero())
                .normalize_or_zero(),
        };

        let half_w = width * 0.5;
        let left_pos = points[i] + normal * half_w;
        let right_pos = points[i] - normal * half_w;

        // Compute UV.x based on texture mode
        let u = match texture_mode {
            TextureMode::Stretch => {
                if total_length > 0.0 {
                    cumulative[i] / total_length
                } else {
                    0.0
                }
            }
            TextureMode::Tile => cumulative[i],
            TextureMode::DistributePerSegment => {
                // Each segment spans 0..1; use segment_index / segment_count.
                (i as f32) / ((n - 1) as f32)
            }
        };

        // Left vertex (V = 0)
        vertices.push(RibbonVertex {
            position: left_pos.into(),
            normal: normal.into(),
            uv: [u, 0.0],
            color,
        });

        // Right vertex (V = 1)
        vertices.push(RibbonVertex {
            position: right_pos.into(),
            normal: normal.into(),
            uv: [u, 1.0],
            color,
        });
    }

    // --- Generate triangle strip indices ---
    // For each pair of adjacent points, emit 2 triangles (6 indices).
    let num_segments = n - 1;
    let mut indices = Vec::with_capacity(num_segments * 6);

    for seg in 0..num_segments {
        let tl = (seg * 2) as u32; // top-left
        let tr = tl + 1; // top-right
        let bl = tl + 2; // bottom-left
        let br = tl + 3; // bottom-right

        // Triangle 1
        indices.push(tl);
        indices.push(tr);
        indices.push(bl);

        // Triangle 2
        indices.push(bl);
        indices.push(tr);
        indices.push(br);
    }

    (vertices, indices)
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
mod tests;
