#[cfg(test)]
mod tests {
    use super::*;
    use glam::{Vec2, Vec3};

    /// A 3D buffer holding `count` particles that have travelled along +X for
    /// the whole of their recorded history, one unit per step.
    fn moving_particles(count: u32) -> ParticleBuffer<Vec3> {
        let mut buf = ParticleBuffer::<Vec3>::with_capacity(count);
        buf.enable_trail();
        for i in 0..count {
            buf.push(Vec3::new(0.0, i as f32 * 10.0, 0.0), Vec3::X, 1.0);
        }
        for step in 1..TRAIL_SAMPLES {
            for (i, position) in buf.positions_mut().iter_mut().enumerate() {
                *position = Vec3::new(step as f32, i as f32 * 10.0, 0.0);
            }
            buf.record_trail();
        }
        buf
    }

    #[test]
    fn trail_geometry_emits_one_strip_per_particle() {
        let buf = moving_particles(3);
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        build_trail_geometry(&buf, Vec3::Z, &mut vertices, &mut indices);
        assert_eq!(vertices.len(), 3 * TRAIL_VERTICES_PER_PARTICLE);
        assert_eq!(indices.len(), 3 * TRAIL_INDICES_PER_PARTICLE);
    }

    #[test]
    fn trail_geometry_is_a_connected_strip() {
        let buf = moving_particles(1);
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        build_trail_geometry(&buf, Vec3::Z, &mut vertices, &mut indices);
        // Segment j's far edge and segment j+1's near edge must be the *same*
        // two vertices, which is what makes the ribbon connected rather than a
        // row of separate quads.
        for j in 0..TRAIL_SAMPLES - 2 {
            let seg = &indices[j * 6..j * 6 + 6];
            let next = &indices[(j + 1) * 6..(j + 1) * 6 + 6];
            assert_eq!(seg[2], next[0], "segment {j} far edge != next near edge");
            assert_eq!(seg[4], next[1], "segment {j} far edge pair != next near pair");
            assert!(
                seg.iter().all(|i| (*i as usize) < vertices.len()),
                "segment {j} indexes past the vertex list"
            );
        }
    }

    #[test]
    fn trail_ribbon_is_widened_across_the_view_axis() {
        let buf = moving_particles(1);
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        build_trail_geometry(&buf, Vec3::Z, &mut vertices, &mut indices);
        // Newest sample: the two edges straddle the particle position, offset
        // perpendicular to travel (+X) and to the view axis (+Z) — i.e. along Y.
        let left = Vec3::from(vertices[0].position);
        let right = Vec3::from(vertices[1].position);
        let head = buf.trails().expect("trail enabled")[0][0];
        assert!(
            ((left + right) * 0.5 - head).length() < 1e-5,
            "ribbon edges must straddle the particle: {left} .. {right} vs {head}"
        );
        let across = right - left;
        assert!(across.length() > 0.0, "ribbon must have width");
        assert!(across.x.abs() < 1e-5, "width must not run along travel");
        assert!(across.z.abs() < 1e-5, "width must not run along the view axis");
    }

    #[test]
    fn trail_ribbon_tapers_to_nothing_at_the_tail() {
        let buf = moving_particles(1);
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        build_trail_geometry(&buf, Vec3::Z, &mut vertices, &mut indices);
        let head_width = (Vec3::from(vertices[1].position)
            - Vec3::from(vertices[0].position))
        .length();
        let tail = TRAIL_VERTICES_PER_PARTICLE - 2;
        let tail_width = (Vec3::from(vertices[tail + 1].position)
            - Vec3::from(vertices[tail].position))
        .length();
        assert!(head_width > tail_width, "ribbon must taper toward the tail");
        assert!(tail_width < 1e-6, "tail width must reach zero");
        assert_eq!(vertices[tail].color[3], 0.0, "tail must fade out");
        assert!(vertices[0].color[3] > 0.0, "head must be opaque");
    }

    #[test]
    fn trail_ribbon_width_follows_the_authored_particle_size() {
        let mut buf = moving_particles(1);
        buf.enable_size();
        buf.sizes_mut().expect("size enabled")[0] = 4.0;
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        build_trail_geometry(&buf, Vec3::Z, &mut vertices, &mut indices);
        let width =
            (Vec3::from(vertices[1].position) - Vec3::from(vertices[0].position)).length();
        assert!(
            (width - 4.0).abs() < 1e-5,
            "head ribbon must be one particle size across, got {width}"
        );
    }

    #[test]
    fn trail_geometry_without_recorded_history_is_empty() {
        let mut buf = ParticleBuffer::<Vec3>::with_capacity(2);
        buf.push(Vec3::ZERO, Vec3::X, 1.0);
        let mut vertices = vec![VfxGeometryVertex {
            position: [9.0, 9.0, 9.0],
            uv: [0.0, 0.0],
            color: [1.0; 4],
        }];
        let mut indices = vec![7u32];
        build_trail_geometry(&buf, Vec3::Z, &mut vertices, &mut indices);
        assert!(vertices.is_empty(), "stale vertices must be cleared");
        assert!(indices.is_empty(), "stale indices must be cleared");
    }

    #[test]
    fn trail_geometry_widens_a_motionless_particle() {
        // A particle that has not moved has no travel direction; the ribbon
        // must still have width rather than collapsing into an invisible line.
        let mut buf = ParticleBuffer::<Vec2>::with_capacity(1);
        buf.enable_trail();
        buf.push(Vec2::ZERO, Vec2::ZERO, 1.0);
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        build_trail_geometry(&buf, Vec3::Z, &mut vertices, &mut indices);
        assert_eq!(vertices.len(), TRAIL_VERTICES_PER_PARTICLE);
        let width =
            (Vec3::from(vertices[1].position) - Vec3::from(vertices[0].position)).length();
        assert!(width > 0.0, "a motionless particle still needs ribbon width");
    }
}

#[cfg(all(test, feature = "particles3d"))]
mod mesh_tests {
    use super::*;
    use acacia_mesh::{BoundingBox, VertexFormat};

    fn triangle(indices: Vec<u32>, uvs: Vec<[f32; 2]>, colors: Vec<[f32; 4]>) -> Mesh {
        Mesh {
            positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            normals: vec![[0.0, 0.0, 1.0]; 3],
            uvs,
            uv_sets: Vec::new(),
            colors,
            tangents: Vec::new(),
            indices,
            bounds: BoundingBox {
                min: [0.0, 0.0, 0.0],
                max: [1.0, 1.0, 0.0],
            },
            vertex_format: VertexFormat::PositionNormal,
            lods: Vec::new(),
        }
    }

    #[test]
    fn mesh_geometry_copies_positions_uvs_and_colors() {
        let mesh = triangle(
            vec![0, 1, 2],
            vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
            vec![[1.0, 0.0, 0.0, 1.0]; 3],
        );
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        build_mesh_geometry(&mesh, &mut vertices, &mut indices);
        assert_eq!(vertices.len(), 3);
        assert_eq!(indices, vec![0, 1, 2]);
        assert_eq!(vertices[1].position, [1.0, 0.0, 0.0]);
        assert_eq!(vertices[2].uv, [0.0, 1.0]);
        assert_eq!(vertices[0].color, [1.0, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn mesh_geometry_defaults_missing_uvs_and_colors() {
        let mesh = triangle(vec![0, 1, 2], Vec::new(), Vec::new());
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        build_mesh_geometry(&mesh, &mut vertices, &mut indices);
        assert_eq!(vertices.len(), 3);
        // Opaque white leaves the emitter's own instance tint untouched.
        assert_eq!(vertices[0].color, [1.0, 1.0, 1.0, 1.0]);
        assert_eq!(vertices[0].uv, [FULL_UV_RECT[0], FULL_UV_RECT[1]]);
    }

    #[test]
    fn mesh_geometry_without_indices_is_a_sequential_triangle_list() {
        let mesh = triangle(Vec::new(), Vec::new(), Vec::new());
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        build_mesh_geometry(&mesh, &mut vertices, &mut indices);
        assert_eq!(indices, vec![0, 1, 2]);
    }

    #[test]
    fn mesh_geometry_rejects_out_of_range_indices() {
        let mesh = triangle(vec![0, 1, 9], Vec::new(), Vec::new());
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        build_mesh_geometry(&mesh, &mut vertices, &mut indices);
        assert!(
            indices.iter().all(|i| (*i as usize) < vertices.len()),
            "no index may point past the uploaded vertices: {indices:?}"
        );
        assert_eq!(indices.len() % 3, 0, "index count must stay triangulated");
    }

    #[test]
    fn mesh_geometry_truncates_a_partial_triangle() {
        let mesh = triangle(vec![0, 1, 2, 0, 1], Vec::new(), Vec::new());
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        build_mesh_geometry(&mesh, &mut vertices, &mut indices);
        assert_eq!(indices, vec![0, 1, 2]);
    }
}
