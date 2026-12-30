use super::*;
use bytemuck::Zeroable;

#[test]
fn shadow_config_defaults() {
    let config = ShadowConfig::default();
    assert_eq!(config.cascade_count, 2);
    assert_eq!(config.atlas_size, 2048);
    assert_eq!(config.max_distance, 1000.0);
    assert_eq!(config.depth_bias, 0.005);
    assert_eq!(config.slope_bias, 1.5);
    assert_eq!(config.normal_bias, 0.02);
    assert_eq!(config.filter, ShadowFilter::Pcf);
    assert_eq!(config.cascade_split_lambda, 0.5);
}

#[test]
fn shadow_atlas_default_is_none() {
    let atlas = ShadowAtlas::default();
    assert!(atlas.texture.is_none());
    assert!(atlas.view.is_none());
}

#[test]
fn shadow_state_default() {
    let state = ShadowState::default();
    assert!(state.cascades.is_empty());
    assert!(state.local_shadows.is_empty());
    assert_eq!(state.light_direction, Vec3::NEG_Y);
}

#[test]
fn shadow_buffer_size() {
    assert_eq!(std::mem::size_of::<ShadowBuffer>(), 6560);
    assert_eq!(std::mem::offset_of!(ShadowBuffer, local_light_vp) % 16, 0);
    assert_eq!(std::mem::offset_of!(ShadowBuffer, local_uv_rects) % 16, 0);
    assert_eq!(std::mem::offset_of!(ShadowBuffer, cascade_bias) % 16, 0);
    assert_eq!(std::mem::offset_of!(ShadowBuffer, local_bias) % 16, 0);
}

#[test]
fn shadow_buffer_alignment() {
    assert_eq!(std::mem::align_of::<ShadowBuffer>(), 4);
}

#[test]
fn cascade_splits_count() {
    let splits = compute_cascade_splits(0.1, 100.0, 2, 0.5);
    assert_eq!(splits.len(), 3);

    let splits = compute_cascade_splits(0.1, 100.0, 4, 0.5);
    assert_eq!(splits.len(), 5);
}

#[test]
fn cascade_splits_monotonically_increasing() {
    let splits = compute_cascade_splits(0.1, 1000.0, 4, 0.5);
    for i in 1..splits.len() {
        assert!(
            splits[i] > splits[i - 1],
            "splits[{}]={} <= splits[{}]={}",
            i,
            splits[i],
            i - 1,
            splits[i - 1]
        );
    }
}

#[test]
fn cascade_splits_start_and_end() {
    let near = 0.1;
    let far = 500.0;
    let splits = compute_cascade_splits(near, far, 3, 0.5);
    assert_eq!(splits[0], near);
    assert!((splits[3] - far).abs() < 1e-3);
}

#[test]
fn cascade_splits_uniform_when_lambda_zero() {
    let near = 1.0;
    let far = 100.0;
    let splits = compute_cascade_splits(near, far, 3, 0.0);
    let expected_step = (far - near) / 3.0;
    for (i, &split) in splits.iter().enumerate().skip(1) {
        let expected = near + expected_step * i as f32;
        assert!(
            (split - expected).abs() < 1e-4,
            "splits[{i}]={split} expected {expected}",
        );
    }
}

#[test]
fn cascade_splits_logarithmic_when_lambda_one() {
    let near = 1.0;
    let far = 1000.0;
    let splits = compute_cascade_splits(near, far, 3, 1.0);
    let ratio = far / near;
    for (i, &split) in splits.iter().enumerate().skip(1) {
        let p = i as f32 / 3.0;
        let expected = near * ratio.powf(p);
        assert!(
            (split - expected).abs() < 1e-2,
            "splits[{i}]={split} expected {expected}",
        );
    }
}

#[test]
fn cascade_view_proj_produces_valid_matrix() {
    let light_dir = Vec3::new(-0.5, -1.0, -0.3).normalize();
    let corners = [
        Vec3::new(-10.0, -10.0, -1.0),
        Vec3::new(10.0, -10.0, -1.0),
        Vec3::new(-10.0, 10.0, -1.0),
        Vec3::new(10.0, 10.0, -1.0),
        Vec3::new(-20.0, -20.0, -50.0),
        Vec3::new(20.0, -20.0, -50.0),
        Vec3::new(-20.0, 20.0, -50.0),
        Vec3::new(20.0, 20.0, -50.0),
    ];

    let vp = compute_cascade_view_proj(light_dir, &corners, CASCADE_RESOLUTION);

    for corner in corners {
        let ndc = vp.project_point3(corner);
        assert!(
            ndc.x.abs() <= 1.0001 && ndc.y.abs() <= 1.0001 && (-0.0001..=1.0001).contains(&ndc.z),
            "cascade corner must lie inside the shadow clip volume: {ndc:?}"
        );
    }

    // Matrix should have non-zero determinant (invertible)
    let det = vp.determinant();
    assert!(det.abs() > 1e-10, "view-proj determinant should be non-zero, got {det}");

    // All elements should be finite
    for i in 0..4 {
        for j in 0..4 {
            assert!(vp.col(i)[j].is_finite(), "vp[{i}][{j}] is not finite: {}", vp.col(i)[j]);
        }
    }
}

#[test]
fn cascade_view_proj_with_straight_down_light() {
    let light_dir = Vec3::NEG_Y;
    let corners = [
        Vec3::new(-5.0, -5.0, -5.0),
        Vec3::new(5.0, -5.0, -5.0),
        Vec3::new(-5.0, 5.0, -5.0),
        Vec3::new(5.0, 5.0, -5.0),
        Vec3::new(-5.0, -5.0, 5.0),
        Vec3::new(5.0, -5.0, 5.0),
        Vec3::new(-5.0, 5.0, 5.0),
        Vec3::new(5.0, 5.0, 5.0),
    ];

    let vp = compute_cascade_view_proj(light_dir, &corners, CASCADE_RESOLUTION);
    let det = vp.determinant();
    assert!(det.abs() > 1e-10, "determinant should be non-zero");
}

#[test]
fn cascade_data_stores_viewport() {
    let data = CascadeData {
        view_proj: Mat4::IDENTITY,
        split_depth: 50.0,
        viewport: [0, 0, 1024, 1024],
        uv_rect: [0.0, 0.0, 0.5, 0.5],
    };
    assert_eq!(data.viewport[2], 1024);
    assert_eq!(data.uv_rect[2], 0.5);
    assert_eq!(data.split_depth, 50.0);
}

#[test]
fn shadow_buffer_is_zeroed() {
    let buf = ShadowBuffer::zeroed();
    assert_eq!(buf.cascade_count, 0);
    assert_eq!(buf.local_shadow_count, 0);
    assert_eq!(buf.filter_mode, 0);
    assert_eq!(buf.use_cascade_array, 0);
    assert_eq!(buf.cascade_bias, [[0.0; 4]; MAX_CASCADES]);
    assert_eq!(buf.local_bias, [[0.0; 4]; MAX_LOCAL_SHADOW_SLOTS]);
}

#[test]
fn atlas_layout_places_tiles_inside_atlas() {
    let layout = compute_shadow_atlas_layout(1024, 10);
    assert_eq!(layout.columns, 4);
    assert_eq!(layout.rows, 3);
    assert_eq!(layout.tile_size, 256);

    for tile in 0..10 {
        let [x, y, w, h] = shadow_tile_viewport(layout, tile);
        assert!(x + w <= layout.atlas_size);
        assert!(y + h <= layout.atlas_size);
    }
}

#[test]
fn atlas_uv_rect_matches_pixel_viewport() {
    let layout = compute_shadow_atlas_layout(1024, 4);
    let rect = shadow_tile_uv_rect(layout, 2);
    assert_eq!(rect, [0.0, 0.5, 0.5, 0.5]);
}

#[test]
fn local_light_view_proj_matrices_are_finite() {
    let spot_vp = compute_spot_light_view_proj(Vec3::ZERO, Vec3::NEG_Z, 0.5, 25.0);
    let point_vp = compute_point_cube_face_view_proj(Vec3::ZERO, 0, 25.0);

    for matrix in [spot_vp, point_vp] {
        assert!(matrix.determinant().abs() > 1e-10);
        for i in 0..4 {
            for j in 0..4 {
                assert!(matrix.col(i)[j].is_finite());
            }
        }
    }
}

/// Reference WebGPU/D3D cube-map mapping: returns `(face, u, v)` for a
/// direction, with face layer order `+X,-X,+Y,-Y,+Z,-Z` and `u,v` in [0,1]
/// with the standard `(sc/|ma|+1)/2`, `(tc/|ma|+1)/2` formulas.
fn reference_cube_face_uv(d: Vec3) -> (u32, f32, f32) {
    let a = d.abs();
    let (face, sc, tc, ma);
    if a.x >= a.y && a.x >= a.z {
        if d.x >= 0.0 {
            face = 0;
            sc = -d.z;
            tc = -d.y;
            ma = a.x;
        } else {
            face = 1;
            sc = d.z;
            tc = -d.y;
            ma = a.x;
        }
    } else if a.y >= a.z {
        if d.y >= 0.0 {
            face = 2;
            sc = d.x;
            tc = d.z;
            ma = a.y;
        } else {
            face = 3;
            sc = d.x;
            tc = -d.z;
            ma = a.y;
        }
    } else if d.z >= 0.0 {
        face = 4;
        sc = d.x;
        tc = -d.y;
        ma = a.z;
    } else {
        face = 5;
        sc = -d.x;
        tc = -d.y;
        ma = a.z;
    }
    ((face), (sc / ma) * 0.5 + 0.5, (tc / ma) * 0.5 + 0.5)
}

/// The cube-array render VPs must agree with hardware cube sampling: a
/// world direction `d` projected by the face VP for `reference_cube_face_uv`'s
/// face must land at the same framebuffer UV the GPU samples for `d`. This is
/// the correctness contract behind `texture_depth_cube_array` point shadows.
#[test]
fn cube_face_view_proj_matches_hardware_cube_uv() {
    let position = Vec3::new(2.0, -3.0, 1.5);
    let range = 40.0;
    let dirs = [
        Vec3::new(0.9, 0.2, -0.3),
        Vec3::new(-0.8, 0.1, 0.25),
        Vec3::new(0.15, 0.95, 0.2),
        Vec3::new(0.2, -0.9, -0.15),
        Vec3::new(0.1, -0.2, 0.97),
        Vec3::new(-0.12, 0.18, -0.93),
        Vec3::new(0.5, 0.5, 0.3),
        Vec3::new(-0.4, -0.6, 0.2),
    ];
    for d in dirs {
        let (face, u_expected, v_expected) = reference_cube_face_uv(d);
        let vp = compute_point_cube_face_view_proj(position, face, range);
        // Project a world point along `d` from the light.
        let world = position + d * 5.0;
        let clip = vp * Vec4::new(world.x, world.y, world.z, 1.0);
        assert!(clip.w > 0.0, "point should be in front of face {face}");
        let ndc = clip.truncate() / clip.w;
        // NDC -> framebuffer UV (y flips for top-left texture origin).
        let u = ndc.x * 0.5 + 0.5;
        let v = -ndc.y * 0.5 + 0.5;
        assert!(
            (u - u_expected).abs() < 1e-4 && (v - v_expected).abs() < 1e-4,
            "face {face}: dir {d:?} projected to uv ({u:.5},{v:.5}), \
                 hardware samples ({u_expected:.5},{v_expected:.5})"
        );
        // Depth stored must be reconstructible from the major axis, matching
        // `linear_depth_to_ndc(major, near, far)` used by the lit shader.
        let near = LOCAL_SHADOW_NEAR_PLANE;
        let far = range.max(near + 0.001);
        let major = (d * 5.0).abs().max_element();
        let expected_depth = far * (1.0 - near / major) / (far - near);
        assert!(
            (ndc.z - expected_depth).abs() < 1e-4,
            "face {face}: stored ndc.z {:.5} != major-axis reconstruction {:.5}",
            ndc.z,
            expected_depth
        );
    }
}

/// The width in texels of the square a test cascade renders into.
const CASCADE_RESOLUTION: u32 = 1024;

fn sample_cascade_corners() -> [Vec3; 8] {
    [
        Vec3::new(-10.0, -10.0, -1.0),
        Vec3::new(10.0, -10.0, -1.0),
        Vec3::new(-10.0, 10.0, -1.0),
        Vec3::new(10.0, 10.0, -1.0),
        Vec3::new(-20.0, -20.0, -50.0),
        Vec3::new(20.0, -20.0, -50.0),
        Vec3::new(-20.0, 20.0, -50.0),
        Vec3::new(20.0, 20.0, -50.0),
    ]
}

/// The depth pass clips anything outside NDC z in [0, 1] and the lit shader
/// treats a receiver outside it as unshadowed, so the slice the cascade covers
/// has to land inside the clip volume.
#[test]
fn cascade_view_proj_keeps_the_slice_inside_the_clip_volume() {
    let corners = sample_cascade_corners();
    for light_dir in [
        Vec3::new(-0.5, -1.0, -0.3).normalize(),
        Vec3::NEG_Y,
        Vec3::new(0.2, -0.4, 0.9).normalize(),
    ] {
        let vp = compute_cascade_view_proj(light_dir, &corners, CASCADE_RESOLUTION);
        for corner in corners {
            let clip = vp * corner.extend(1.0);
            let ndc = clip.truncate() / clip.w;
            assert!(
                ndc.x.abs() <= 1.0 + 1e-4 && ndc.y.abs() <= 1.0 + 1e-4,
                "light {light_dir:?}: corner {corner:?} lands outside the map at {ndc:?}"
            );
            assert!(
                (-1e-4..=1.0 + 1e-4).contains(&ndc.z),
                "light {light_dir:?}: corner {corner:?} has depth {} outside [0, 1]",
                ndc.z
            );
        }
    }
}

/// A camera moving by less than a texel must not slide the cascade across the
/// scene. The cascade keeps its texel size, and a fixed point either stays on
/// its texel or moves by whole texels.
#[test]
fn cascade_view_proj_moves_only_by_whole_texels() {
    let light_dir = Vec3::new(-0.5, -1.0, -0.3).normalize();
    let corners = sample_cascade_corners();
    let probe = Vec3::new(3.0, 1.5, -20.0);
    let texel_of = |view_proj: Mat4| {
        let clip = view_proj * probe.extend(1.0);
        clip.truncate().truncate() / clip.w * (CASCADE_RESOLUTION as f32 * 0.5)
    };
    let base = compute_cascade_view_proj(light_dir, &corners, CASCADE_RESOLUTION);

    for step in 1..=8 {
        let offset = Vec3::new(0.011, -0.007, 0.013) * step as f32;
        let moved = corners.map(|corner| corner + offset);
        let view_proj = compute_cascade_view_proj(light_dir, &moved, CASCADE_RESOLUTION);

        for axis in 0..3 {
            let drift = (view_proj.col(axis) - base.col(axis)).abs().max_element();
            assert!(
                drift < 1e-6,
                "step {step}: the texel size changed (axis {axis} drifts by {drift})"
            );
        }
        let shift = texel_of(view_proj) - texel_of(base);
        let off_grid = (shift - shift.round()).abs().max_element();
        assert!(
            off_grid < 1e-2,
            "step {step}: the probe moved by {shift:?} texels, not by whole texels"
        );
    }
}

/// The square a cascade renders into leaves one texel of room on every side
/// of the slice's bounding sphere, so a snapped origin never cuts the sphere.
#[test]
fn cascade_view_proj_covers_the_bounding_sphere_plus_one_texel() {
    let corners = [
        Vec3::new(-1.0, -1.0, -1.0),
        Vec3::new(1.0, -1.0, -1.0),
        Vec3::new(-1.0, 1.0, -1.0),
        Vec3::new(1.0, 1.0, -1.0),
        Vec3::new(-1.0, -1.0, 1.0),
        Vec3::new(1.0, -1.0, 1.0),
        Vec3::new(-1.0, 1.0, 1.0),
        Vec3::new(1.0, 1.0, 1.0),
    ];
    let resolution = 64;
    let radius = (3.0f32.sqrt() * CASCADE_RADIUS_STEPS).ceil() / CASCADE_RADIUS_STEPS;
    let half_extent = radius * resolution as f32 / (resolution as f32 - 2.0);
    let texel = 2.0 * half_extent / resolution as f32;
    assert!((half_extent - texel - radius).abs() < 1e-5);
    let vp = compute_cascade_view_proj(Vec3::NEG_Z, &corners, resolution);
    let one_world_unit_right = vp.transform_vector3(Vec3::X).length();
    let one_world_unit_up = vp.transform_vector3(Vec3::Y).length();
    assert!(
        (one_world_unit_right - 1.0 / half_extent).abs() < 1e-5,
        "{one_world_unit_right}"
    );
    assert!(
        (one_world_unit_up - 1.0 / half_extent).abs() < 1e-5,
        "{one_world_unit_up}"
    );
}

#[test]
fn point_cube_face_matrices_mirror_while_spot_and_cascade_preserve_winding() {
    let corners = [
        Vec3::new(-5.0, -5.0, -5.0),
        Vec3::new(5.0, -5.0, -5.0),
        Vec3::new(-5.0, 5.0, -5.0),
        Vec3::new(5.0, 5.0, -5.0),
        Vec3::new(-5.0, -5.0, 5.0),
        Vec3::new(5.0, -5.0, 5.0),
        Vec3::new(-5.0, 5.0, 5.0),
        Vec3::new(5.0, 5.0, 5.0),
    ];
    let spot = compute_spot_light_view_proj(Vec3::ZERO, Vec3::NEG_Z, 0.5, 25.0);
    let cascade = compute_cascade_view_proj(Vec3::NEG_Y, &corners, CASCADE_RESOLUTION);
    // Right-handed DirectX perspective maps -Z to +Z (det < 0), so a normal
    // right-handed view (spot, det +1) has negative view-proj determinant while
    // every mirrored point-cube face (view det -1) has positive determinant.
    assert!(
        spot.determinant() < 0.0,
        "spot view-proj (RH view * RH->LH perspective) must have negative determinant: {}",
        spot.determinant()
    );
    assert!(
        cascade.determinant() < 0.0,
        "cascade view-proj (RH view * RH->LH ortho) must have negative determinant: {}",
        cascade.determinant()
    );
    for face in 0..POINT_SHADOW_FACE_COUNT {
        let point = compute_point_cube_face_view_proj(Vec3::new(1.0, 2.0, 3.0), face, 25.0);
        assert!(
            point.determinant() > 0.0,
            "point cube face {face} (mirrored view * RH->LH perspective) must have positive determinant: {}",
            point.determinant()
        );
        let (forward, right, up) = point_cube_face_basis(face);
        let basis_det = right.cross(up).dot(-forward);
        assert!(
            (basis_det + 1.0).abs() < 1e-6,
            "point cube face {face} view basis determinant must be -1, got {basis_det}"
        );
    }
}

#[test]
fn area_light_active_cube_faces_culls_only_wholly_behind_faces() {
    // Axis-aligned emitters omit only the opposite face (5 active).
    assert_eq!(
        area_light_active_cube_faces(Vec3::Z),
        [true, true, true, true, true, false]
    );
    assert_eq!(
        area_light_active_cube_faces(Vec3::NEG_X),
        [false, true, true, true, true, true]
    );
    // Zero normal falls back to +Z.
    assert_eq!(
        area_light_active_cube_faces(Vec3::ZERO),
        [true, true, true, true, true, false]
    );
    // 45-degree two-axis diagonal omits both opposite faces (4 active).
    assert_eq!(
        area_light_active_cube_faces(Vec3::new(1.0, 0.0, 1.0)),
        [true, false, true, true, true, false]
    );
    assert_eq!(
        area_light_active_cube_faces(Vec3::new(1.0, 0.0, -1.0)),
        [true, false, true, true, false, true]
    );
    // Three-axis diagonal intersects all 6 faces.
    assert_eq!(
        area_light_active_cube_faces(Vec3::new(1.0, 1.0, 1.0)),
        [true, true, true, true, true, true]
    );

    // Every skipped face must contain zero rays in front of the emitter plane.
    for normal in [
        Vec3::X,
        Vec3::NEG_Y,
        Vec3::Z,
        Vec3::new(1.0, 0.0, 1.0).normalize(),
        Vec3::new(-1.0, 1.0, 0.0).normalize(),
        Vec3::new(0.2, -0.9, 0.4).normalize(),
        Vec3::new(1.0, 1.0, 1.0).normalize(),
    ] {
        let active = area_light_active_cube_faces(normal);
        for (face, &is_active) in active.iter().enumerate() {
            if is_active {
                continue;
            }
            let (forward, right, up) = point_cube_face_basis(face as u32);
            for iu in -8..=8 {
                for iv in -8..=8 {
                    let ray = (forward + right * (iu as f32 / 8.0) + up * (iv as f32 / 8.0)).normalize();
                    assert!(
                        ray.dot(normal) <= 1e-4,
                        "inactive face {face} for normal {normal:?} had forward ray {ray:?} (dot={})",
                        ray.dot(normal)
                    );
                }
            }
        }
    }

    // Clipped shadow VP maps arbitrary world points past z/w = 1 so no triangles rasterize.
    for p in [Vec3::ZERO, Vec3::new(12.0, -4.0, 7.5), Vec3::splat(-100.0)] {
        let clip = CLIPPED_SHADOW_VIEW_PROJ * p.extend(1.0);
        assert_eq!(clip, Vec4::new(0.0, 0.0, 2.0, 1.0));
        assert!(clip.z / clip.w > 1.0);
    }
}
