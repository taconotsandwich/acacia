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
mod tests {
    use super::*;

    #[test]
    fn empty_points_returns_empty() {
        let (verts, idxs) = generate_ribbon(
            &[],
            &[],
            &[],
            Vec3::ZERO,
            Vec3::Z,
            LineAlignment::View,
            TextureMode::Stretch,
        );
        assert!(verts.is_empty());
        assert!(idxs.is_empty());
    }

    #[test]
    fn single_point_returns_empty() {
        let (verts, idxs) = generate_ribbon(
            &[Vec3::ZERO],
            &[1.0],
            &[[1.0; 4]],
            Vec3::ZERO,
            Vec3::Z,
            LineAlignment::View,
            TextureMode::Stretch,
        );
        assert!(verts.is_empty());
        assert!(idxs.is_empty());
    }

    #[test]
    fn two_points_vertex_count() {
        let points = vec![Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0)];
        let widths = vec![1.0, 1.0];
        let colors = vec![[1.0; 4]; 2];
        let camera = Vec3::new(0.0, 0.0, 5.0);

        let (verts, idxs) = generate_ribbon(
            &points,
            &widths,
            &colors,
            camera,
            Vec3::Z,
            LineAlignment::View,
            TextureMode::Stretch,
        );
        assert_eq!(verts.len(), 4); // 2 points * 2 verts each
        assert_eq!(idxs.len(), 6); // 1 segment * 6 indices
    }

    #[test]
    fn vertex_count_correctness() {
        // For N points: 2N vertices, 6(N-1) indices
        for n in [2, 3, 5, 10, 100] {
            let points: Vec<Vec3> = (0..n).map(|i| Vec3::new(i as f32, 0.0, 0.0)).collect();
            let widths = vec![1.0; n];
            let colors = vec![[1.0; 4]; n];
            let camera = Vec3::new(0.0, 0.0, 5.0);

            let (verts, idxs) = generate_ribbon(
                &points,
                &widths,
                &colors,
                camera,
                Vec3::Z,
                LineAlignment::View,
                TextureMode::Stretch,
            );
            assert_eq!(verts.len(), 2 * n, "vertex count for n={n}");
            assert_eq!(idxs.len(), 6 * (n - 1), "index count for n={n}");
        }
    }

    #[test]
    fn uv_stretch_monotonic_and_bounds() {
        let points: Vec<Vec3> = (0..10)
            .map(|i| Vec3::new(i as f32, (i as f32).sin(), 0.0))
            .collect();
        let widths = vec![1.0; 10];
        let colors = vec![[1.0; 4]; 10];
        let camera = Vec3::new(0.0, 0.0, 10.0);

        let (verts, _) = generate_ribbon(
            &points,
            &widths,
            &colors,
            camera,
            Vec3::Z,
            LineAlignment::View,
            TextureMode::Stretch,
        );

        // Extract UV.x from left vertices (even indices)
        let uvs: Vec<f32> = verts.iter().step_by(2).map(|v| v.uv[0]).collect();

        // Should start at 0.0
        assert!((uvs[0] - 0.0).abs() < 1e-6, "first UV.x should be 0.0");
        // Should end at 1.0
        assert!(
            (uvs[uvs.len() - 1] - 1.0).abs() < 1e-6,
            "last UV.x should be 1.0"
        );
        // Should be monotonically non-decreasing
        for i in 1..uvs.len() {
            assert!(
                uvs[i] >= uvs[i - 1] - 1e-6,
                "UV.x should be monotonic at i={i}"
            );
        }
    }

    #[test]
    fn uv_v_coordinates() {
        let points = vec![Vec3::ZERO, Vec3::X];
        let widths = vec![1.0; 2];
        let colors = vec![[1.0; 4]; 2];
        let camera = Vec3::new(0.0, 0.0, 5.0);

        let (verts, _) = generate_ribbon(
            &points,
            &widths,
            &colors,
            camera,
            Vec3::Z,
            LineAlignment::View,
            TextureMode::Stretch,
        );

        // Left vertices (even) should have V=0, right (odd) should have V=1
        for (i, v) in verts.iter().enumerate() {
            if i % 2 == 0 {
                assert_eq!(v.uv[1], 0.0, "left vertex UV.y should be 0.0");
            } else {
                assert_eq!(v.uv[1], 1.0, "right vertex UV.y should be 1.0");
            }
        }
    }

    #[test]
    fn billboard_faces_camera() {
        let camera = Vec3::new(0.0, 0.0, 10.0);
        let points = vec![
            Vec3::new(-2.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(2.0, 0.0, 0.0),
        ];
        let widths = vec![1.0; 3];
        let colors = vec![[1.0; 4]; 3];

        let (verts, idxs) = generate_ribbon(
            &points,
            &widths,
            &colors,
            camera,
            Vec3::Z,
            LineAlignment::View,
            TextureMode::Stretch,
        );

        // For each triangle, check that the face normal is roughly aligned with
        // the view direction from the triangle center to the camera.
        for tri in idxs.chunks(3) {
            let v0 = Vec3::from(verts[tri[0] as usize].position);
            let v1 = Vec3::from(verts[tri[1] as usize].position);
            let v2 = Vec3::from(verts[tri[2] as usize].position);

            let center = (v0 + v1 + v2) / 3.0;
            let view_dir = (camera - center).normalize();
            let face_normal = (v1 - v0).cross(v2 - v0).normalize_or_zero();

            let dot = face_normal.dot(view_dir).abs();
            assert!(
                dot > 0.9,
                "face normal should roughly face camera, got dot={dot}"
            );
        }
    }

    #[test]
    fn width_interpolation() {
        let points = vec![
            Vec3::ZERO,
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(2.0, 0.0, 0.0),
        ];
        let widths = interpolate_widths(&points, 2.0, 0.0);
        assert_eq!(widths.len(), 3);
        assert!((widths[0] - 2.0).abs() < 1e-6);
        assert!((widths[2] - 0.0).abs() < 1e-6);
        // Middle should be ~1.0
        assert!((widths[1] - 1.0).abs() < 1e-6);
    }

    #[test]
    fn color_interpolation() {
        let points = vec![Vec3::ZERO, Vec3::X];
        let start = [1.0, 0.0, 0.0, 1.0];
        let end = [0.0, 1.0, 0.0, 1.0];
        let colors = interpolate_colors(&points, &start, &end);
        assert_eq!(colors.len(), 2);
        assert_eq!(colors[0], start);
        assert_eq!(colors[1], end);
    }

    #[test]
    fn zero_width_no_panic() {
        let points = vec![Vec3::ZERO, Vec3::X];
        let widths = vec![0.0, 0.0];
        let colors = vec![[1.0; 4]; 2];
        let camera = Vec3::new(0.0, 0.0, 5.0);

        let (verts, idxs) = generate_ribbon(
            &points,
            &widths,
            &colors,
            camera,
            Vec3::Z,
            LineAlignment::View,
            TextureMode::Stretch,
        );
        assert_eq!(verts.len(), 4);
        assert_eq!(idxs.len(), 6);
    }

    #[test]
    fn negative_width_clamped() {
        let points = vec![Vec3::ZERO, Vec3::X];
        let widths = vec![-1.0, -2.0];
        let colors = vec![[1.0; 4]; 2];
        let camera = Vec3::new(0.0, 0.0, 5.0);

        let (verts, _) = generate_ribbon(
            &points,
            &widths,
            &colors,
            camera,
            Vec3::Z,
            LineAlignment::View,
            TextureMode::Stretch,
        );
        // Negative widths should be clamped to 0, so left == right position
        for pair in verts.chunks(2) {
            assert_eq!(pair[0].position, pair[1].position);
        }
    }

    #[test]
    fn transform_z_alignment() {
        let camera = Vec3::new(0.0, 10.0, 0.0);
        let points = vec![Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0)];
        let widths = vec![2.0; 2];
        let colors = vec![[1.0; 4]; 2];

        let (verts, _) = generate_ribbon(
            &points,
            &widths,
            &colors,
            camera,
            Vec3::Z,
            LineAlignment::TransformZ,
            TextureMode::Stretch,
        );

        // With TransformZ and X-axis tangent, normal = cross(X, Z) = -Y
        // So vertices should be displaced in the Y direction
        assert_eq!(verts.len(), 4);
        let left = Vec3::from(verts[0].position);
        let right = Vec3::from(verts[1].position);
        let diff = left - right;
        // Should be displaced along Y (or -Y)
        assert!(diff.y.abs() > 1.0, "TransformZ should displace along Y");
    }

    #[test]
    fn tile_texture_mode_uses_distance() {
        let points = vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(3.0, 0.0, 0.0),
            Vec3::new(7.0, 0.0, 0.0),
        ];
        let widths = vec![1.0; 3];
        let colors = vec![[1.0; 4]; 3];
        let camera = Vec3::new(0.0, 0.0, 5.0);

        let (verts, _) = generate_ribbon(
            &points,
            &widths,
            &colors,
            camera,
            Vec3::Z,
            LineAlignment::View,
            TextureMode::Tile,
        );

        let u0 = verts[0].uv[0];
        let u1 = verts[2].uv[0];
        let u2 = verts[4].uv[0];

        assert!((u0 - 0.0).abs() < 1e-6);
        assert!((u1 - 3.0).abs() < 1e-6);
        assert!((u2 - 7.0).abs() < 1e-6);
    }
}
