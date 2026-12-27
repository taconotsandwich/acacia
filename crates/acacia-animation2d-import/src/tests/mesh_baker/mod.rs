use glam::{Affine2, Vec2};

use super::*;

fn solid_circle_rgba(width: u32, height: u32, center: Vec2, radius: f32) -> Vec<u8> {
    let mut rgba = vec![0u8; (width * height * 4) as usize];
    for y in 0..height {
        for x in 0..width {
            let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
            if p.distance(center) <= radius {
                let idx = ((y * width + x) * 4) as usize;
                rgba[idx] = 255;
                rgba[idx + 1] = 200;
                rgba[idx + 2] = 100;
                rgba[idx + 3] = 255;
            }
        }
    }
    rgba
}

fn rect_rgba(width: u32, height: u32, x0: u32, y0: u32, x1: u32, y1: u32) -> Vec<u8> {
    let mut rgba = vec![0u8; (width * height * 4) as usize];
    for y in y0..y1.min(height) {
        for x in x0..x1.min(width) {
            let idx = ((y * width + x) * 4) as usize;
            rgba[idx..idx + 4].copy_from_slice(&[255, 255, 255, 255]);
        }
    }
    rgba
}

#[test]
fn bakes_circle_silhouette_with_valid_uvs_and_ccw_triangles() {
    let rgba = solid_circle_rgba(32, 32, Vec2::new(16.0, 16.0), 10.0);
    let options = SpriteMeshBakeOptions {
        alpha_threshold: 128,
        simplify_tolerance: 1.0,
        outline_padding: 0.5,
        interior_grid_spacing: 6.0,
        pixels_per_unit: 16.0,
        pivot: Vec2::splat(0.5),
        max_vertices: 256,
    };

    let mesh = bake_sprite_mesh(&rgba, 32, 32, &options).expect("circle must bake");
    assert!(mesh.vertices.len() >= 6);
    assert!(usize::from(mesh.hull_vertex_count) >= 4);
    assert!(usize::from(mesh.hull_vertex_count) < mesh.vertices.len());
    assert_eq!(mesh.vertices.len(), mesh.uvs.len());
    assert!(mesh.indices.len() >= 3 && mesh.indices.len().is_multiple_of(3));

    for uv in &mesh.uvs {
        assert!((0.0..=1.0).contains(&uv.x) && (0.0..=1.0).contains(&uv.y), "{uv:?}");
    }
    for &[i0, i1, i2] in mesh.indices.as_chunks::<3>().0 {
        let a = mesh.vertices[usize::from(i0)];
        let b = mesh.vertices[usize::from(i1)];
        let c = mesh.vertices[usize::from(i2)];
        let cross = (b - a).perp_dot(c - a);
        assert!(cross > 0.0, "expected CCW triangle in Y-up space, got {cross}");
    }
}

#[test]
fn bakes_disconnected_islands_deterministically() {
    let mut rgba = rect_rgba(32, 16, 2, 2, 10, 14);
    let right = rect_rgba(32, 16, 22, 2, 30, 14);
    for (dst, src) in rgba.iter_mut().zip(&right) {
        *dst = (*dst).max(*src);
    }
    let opts = SpriteMeshBakeOptions::default();
    let mesh_a = bake_sprite_mesh(&rgba, 32, 16, &opts).unwrap();
    let mesh_b = bake_sprite_mesh(&rgba, 32, 16, &opts).unwrap();
    assert_eq!(mesh_a, mesh_b);
    assert!(mesh_a.vertices.len() >= 8);
    assert!(mesh_a.indices.len() >= 12);
}

#[test]
fn rejects_empty_silhouette_and_invalid_inputs() {
    let blank = vec![0u8; 8 * 8 * 4];
    let err = bake_sprite_mesh(&blank, 8, 8, &SpriteMeshBakeOptions::default()).unwrap_err();
    assert!(matches!(err, MeshBakeError::EmptySilhouette { .. }));

    let err = bake_sprite_mesh(&[], 0, 8, &SpriteMeshBakeOptions::default()).unwrap_err();
    assert!(matches!(err, MeshBakeError::ZeroDimensions { .. }));

    let err = bake_sprite_mesh(&[0u8; 4], 4, 4, &SpriteMeshBakeOptions::default()).unwrap_err();
    assert!(matches!(err, MeshBakeError::BufferLengthMismatch { .. }));

    let bad_opts = SpriteMeshBakeOptions {
        pixels_per_unit: 0.0,
        ..SpriteMeshBakeOptions::default()
    };
    assert!(matches!(
        bake_sprite_mesh(&blank, 8, 8, &bad_opts),
        Err(MeshBakeError::InvalidOption {
            field: "pixels_per_unit",
            ..
        })
    ));
}

#[test]
fn rejects_tiny_positive_interior_grid_spacing() {
    let square = rect_rgba(8, 8, 1, 1, 7, 7);
    let tiny_spacing = SpriteMeshBakeOptions {
        outline_padding: 0.0,
        interior_grid_spacing: 1e-9,
        max_vertices: 16,
        ..SpriteMeshBakeOptions::default()
    };
    let res = bake_sprite_mesh(&square, 8, 8, &tiny_spacing);
    assert!(
        matches!(
            res,
            Err(MeshBakeError::InvalidOption {
                field: "interior_grid_spacing",
                ..
            })
        ),
        "expected InvalidOption for tiny interior_grid_spacing, got {res:?}"
    );
}

#[test]
fn auto_bone_weights_normalize_to_one_and_favor_nearest_bone() {
    let bones = vec![
        BoneSegment2D {
            bone_index: 0,
            start: Vec2::new(0.0, 0.0),
            end: Vec2::new(2.0, 0.0),
            radius: 1.0,
        },
        BoneSegment2D {
            bone_index: 1,
            start: Vec2::new(2.0, 0.0),
            end: Vec2::new(4.0, 0.0),
            radius: 1.0,
        },
        BoneSegment2D {
            bone_index: 2,
            start: Vec2::new(4.0, 0.0),
            end: Vec2::new(6.0, 0.0),
            radius: 1.0,
        },
    ];
    let vertices = vec![Vec2::new(0.5, 0.0), Vec2::new(2.0, 0.0), Vec2::new(5.5, 0.1)];

    let influences = compute_auto_bone_weights(&vertices, &bones, 2).expect("weights must compute");
    assert_eq!(influences.vertex_count(), 3);
    assert_eq!(influences.max_per_vertex(), 2);

    for v in 0..3 {
        let slice = influences.vertex(v).unwrap();
        let sum: f32 = slice.iter().map(|inf| inf.weight).sum();
        assert!((sum - 1.0).abs() < 1e-5, "vertex {v} weight sum {sum}");
        assert!(slice[0].weight >= slice[1].weight);
    }
    assert_eq!(influences.vertex(0).unwrap()[0].joint, 0);
    assert_eq!(influences.vertex(2).unwrap()[0].joint, 2);

    let affines = [
        Affine2::from_translation(Vec2::new(0.0, 0.0)),
        Affine2::from_translation(Vec2::new(2.0, 0.0)),
        Affine2::from_translation(Vec2::new(4.0, 0.0)),
    ];
    let bind_positions = compute_bind_positions(&vertices, &influences, &affines).unwrap();
    assert_eq!(bind_positions.len(), 6);
    assert!((bind_positions[0] - Vec2::new(0.5, 0.0)).length() < 1e-5);
}

#[test]
fn auto_bone_weights_rejects_empty_bones_and_zero_max_influences() {
    let verts = [Vec2::ZERO];
    assert!(matches!(
        compute_auto_bone_weights(&verts, &[], 4),
        Err(MeshBakeError::EmptyBoneList)
    ));
    let bones = [BoneSegment2D {
        bone_index: 0,
        start: Vec2::ZERO,
        end: Vec2::X,
        radius: 0.5,
    }];
    assert!(matches!(
        compute_auto_bone_weights(&verts, &bones, 0),
        Err(MeshBakeError::InvalidMaxInfluences { value: 0 })
    ));
}

#[test]
fn bakes_2048x2048_sprite_silhouette_within_interactive_budget() {
    let width = 2048u32;
    let height = 2048u32;
    let mut rgba = vec![0u8; (width * height * 4) as usize];
    // Draw a 2048x2048 character silhouette plus 25,000 interior 1-pixel alpha
    // cutouts (simulating noisy painted alpha inside a large 2K sprite), which
    // creates >25,000 marching-squares loops (~104,000 contour points).
    for y in 128..1920u32 {
        for x in 512..1536u32 {
            let idx = ((y * width + x) * 4) as usize;
            rgba[idx..idx + 4].copy_from_slice(&[240, 200, 180, 255]);
        }
    }
    let mut holes = 0u32;
    for y in (160..1880u32).step_by(5) {
        for x in (540..1500u32).step_by(12) {
            if holes < 25_000 {
                let idx = ((y * width + x) * 4) as usize;
                rgba[idx + 3] = 0;
                holes += 1;
            }
        }
    }
    let opts = SpriteMeshBakeOptions {
        alpha_threshold: 16,
        simplify_tolerance: 2.0,
        outline_padding: 1.0,
        interior_grid_spacing: 96.0,
        pixels_per_unit: 100.0,
        pivot: Vec2::splat(0.5),
        max_vertices: 512,
    };
    let start = std::time::Instant::now();
    let mesh = bake_sprite_mesh(&rgba, width, height, &opts).expect("2048x2048 sprite must bake");
    let elapsed = start.elapsed();
    println!(
        "2048x2048 sprite mesh bake elapsed: {:.2} ms (verts={}, indices={})",
        elapsed.as_secs_f64() * 1000.0,
        mesh.vertices.len(),
        mesh.indices.len()
    );
    assert!(mesh.vertices.len() >= 4 && mesh.vertices.len() <= 512);
    assert!(
        elapsed.as_millis() < 250,
        "expected 2048x2048 sprite mesh bake < 250 ms, took {:.2} ms",
        elapsed.as_secs_f64() * 1000.0
    );
}

#[test]
fn rejects_oversized_dimensions_and_excessive_contour_points() {
    let oversized_w = MAX_MESH_BAKE_DIMENSION + 1;
    let err = bake_sprite_mesh(&[], oversized_w, 16, &SpriteMeshBakeOptions::default()).unwrap_err();
    assert!(
        matches!(
            err,
            MeshBakeError::ImageTooLarge {
                width,
                height: 16,
                max_dimension: MAX_MESH_BAKE_DIMENSION,
            } if width == oversized_w
        ),
        "expected ImageTooLarge, got {err:?}"
    );

    // 512x512 1px checkerboard has 131,072 solid pixels -> 524,288 boundary
    // segments (> MAX_CONTOUR_POINTS_2D = 262,144).
    let w = 512u32;
    let h = 512u32;
    let mut checker = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            if ((x + y) & 1) == 0 {
                checker[((y * w + x) * 4 + 3) as usize] = 255;
            }
        }
    }
    let err = bake_sprite_mesh(&checker, w, h, &SpriteMeshBakeOptions::default()).unwrap_err();
    assert!(
        matches!(
            err,
            MeshBakeError::TooManyContourPoints {
                limit: MAX_CONTOUR_POINTS_2D,
                ..
            }
        ),
        "expected TooManyContourPoints, got {err:?}"
    );
}
