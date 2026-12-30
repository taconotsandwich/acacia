use acacia_core::Color;
use acacia_ecs::{Phase, Res, ResMut, Resource};
use acacia_editor_protocol::viewport::ToolShape;
use acacia_gizmos::GizmoRenderFrame;
use acacia_mesh::cube_mesh;
use acacia_rendering_editor::viewport::ViewportRenderer;
use acacia_rendering_editor::viewport::test_support::tool_drawing::render_ready;
use acacia_rendering_editor::viewport::test_support::tool_drawing::renderer_with_cube;
use glam::Mat4;
use glam::Quat;
use glam::Vec3;

#[test]
fn a_tool_mesh_draws_in_the_world_view() {
    crate::initialize_editor_registry();
    let Some(gpu) = acacia_rendering_editor::viewport_world::shared_test_gpu() else {
        return;
    };
    let project = tempfile::tempdir().unwrap();
    let (mut renderer, mesh) = renderer_with_cube(ViewportRenderer::new_with_gpu(128, 128, gpu), project.path());
    let baseline = render_ready(&mut renderer);
    let (origin, direction) = renderer.ray_at(64.0, 64.0);
    let at = Vec3::from(origin) + Vec3::from(direction) * 4.0;
    renderer.set_tool_shapes(vec![ToolShape::Mesh {
        mesh: mesh.to_string(),
        world: Mat4::from_translation(at).to_cols_array(),
        tint: [1.0, 0.0, 1.0, 1.0],
    }]);

    let drawn = render_ready(&mut renderer);

    let changed = baseline
        .as_chunks::<4>()
        .0
        .iter()
        .zip(drawn.as_chunks::<4>().0)
        .filter(|(before, after)| before != after)
        .count();
    assert!(
        changed > 128,
        "the tool's mesh should cover a visible region, changed {changed} pixels"
    );
}

/// One queued triangle: its three world-space corners and its linear tint.
type CapturedTriangle = ([f32; 3], [f32; 3], [f32; 3], [f32; 4]);

/// The depth-tested triangles queued in each frame, in frame order.
#[derive(Default)]
struct CapturedToolTriangles(Vec<Vec<CapturedTriangle>>);

impl Resource for CapturedToolTriangles {}

fn capture_tool_triangles(frame: Res<GizmoRenderFrame>, mut captured: ResMut<CapturedToolTriangles>) {
    let triangles = frame
        .batch_3d
        .triangles
        .iter()
        .map(|tri| {
            (
                [tri.p0[0], tri.p0[1], tri.p0[2]],
                [tri.p1[0], tri.p1[1], tri.p1[2]],
                [tri.p2[0], tri.p2[1], tri.p2[2]],
                tri.color,
            )
        })
        .collect();
    captured.0.push(triangles);
}

#[test]
fn tool_draw_mesh_pushes_its_transformed_triangles_once_per_frame() {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    let (mut renderer, mesh) = renderer_with_cube(ViewportRenderer::new_without_gpu(64, 64), project.path());
    renderer.app.add_resource(CapturedToolTriangles::default());
    renderer
        .app
        .schedule
        .add_system_to_set(Phase::Render, "CaptureToolTriangles", capture_tool_triangles);
    let world =
        Mat4::from_scale_rotation_translation(Vec3::splat(2.0), Quat::from_rotation_y(0.5), Vec3::new(1.0, 2.0, 3.0));
    let tint = [0.25, 0.5, 1.0, 0.75];
    renderer.set_tool_shapes(vec![ToolShape::Mesh {
        mesh: mesh.to_string(),
        world: world.to_cols_array(),
        tint,
    }]);

    for _ in 0..3 {
        renderer.render();
    }

    let cube = cube_mesh();
    let linear_tint = Color::new(tint[0], tint[1], tint[2], tint[3]).to_linear().to_array();
    let cube_positions = acacia_mesh::engine::positions(&cube);
    let corner = |index: u32| {
        world
            .transform_point3(Vec3::from(cube_positions[index as usize]))
            .to_array()
    };
    let expected: Vec<_> = acacia_mesh::engine::indices(&cube)
        .as_chunks::<3>()
        .0
        .iter()
        .map(|&[a, b, c]| (corner(a), corner(b), corner(c), linear_tint))
        .collect();
    assert!(!expected.is_empty());
    let frames = &renderer.app.world.resource::<CapturedToolTriangles>().0;
    assert_eq!(frames.len(), 3);
    for frame in frames {
        assert_eq!(frame, &expected, "each frame should queue the mesh's triangles once");
    }
}

#[test]
fn screen_square_keeps_its_pixel_size_at_any_distance() {
    crate::initialize_editor_registry();
    let (width, height) = (128, 96);
    let mut renderer = ViewportRenderer::new_without_gpu(width, height);
    renderer.resize_display(width, height, 2.0);
    assert_eq!(renderer.tool_view().size, [64.0, 48.0]);
    let red = [255, 0, 0, 255];
    // Off the pixel grid, so no square edge lies on a pixel centre.
    let (origin, direction) = renderer.ray_at(64.25, 48.25);

    for distance in [3.0, 30.0] {
        let at = Vec3::from(origin) + Vec3::from(direction) * distance;
        renderer.set_tool_shapes(vec![ToolShape::ScreenSquare {
            at: at.to_array(),
            pixels: 8.0,
            color: [1.0, 0.0, 0.0, 1.0],
        }]);
        let overlay = renderer
            .authoring_overlay()
            .expect("a screen square should paint the overlay");
        let painted: Vec<(usize, usize)> = overlay
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
            .filter(|(_, pixel)| **pixel == red)
            .map(|(index, _)| (index % width as usize, index / width as usize))
            .collect();
        let span = |axis: fn(&(usize, usize)) -> usize| {
            let values = painted.iter().map(axis);
            values.clone().max().unwrap() - values.min().unwrap() + 1
        };
        assert_eq!(
            (painted.len(), span(|p| p.0), span(|p| p.1)),
            (256, 16, 16),
            "8 logical pixels at scale 2 should fill 16x16 buffer pixels {distance} units away"
        );
    }
}
