//! What the active editor tool draws: meshes and depth-tested shapes go to
//! the immediate queue once per frame; screen shapes paint the overlay at
//! the same pixel size at any distance.

use std::path::Path;

use acacia_ecs::{Phase, Res, ResMut, Resource};
use acacia_render::{ImmediateDrawLayer, ImmediateDrawQueue, ImmediateVertex};
use glam::{Mat4, Quat, Vec3};

use super::asset_hydration::record_import_output;
use super::*;
use crate::viewport_contract::ToolShape;

/// The depth-tested triangles queued in each frame, in frame order.
#[derive(Default)]
struct CapturedToolTriangles(Vec<Vec<ImmediateVertex>>);

impl Resource for CapturedToolTriangles {}

fn capture_tool_triangles(
    queue: Res<ImmediateDrawQueue>,
    mut captured: ResMut<CapturedToolTriangles>,
) {
    let triangles = queue
        .batch(ImmediateDrawLayer::DepthTested)
        .triangle_vertices();
    captured.0.push(triangles.to_vec());
}

/// A renderer reading `project`'s import store, which holds a cube mesh.
fn renderer_with_cube(
    mut renderer: ViewportRenderer,
    project: &Path,
) -> (ViewportRenderer, AssetId) {
    let mesh = AssetId::new();
    record_import_output(
        project,
        mesh,
        &encode_mesh(&cube_mesh()).unwrap(),
        "acacia.mesh.mesh",
    );
    renderer
        .set_project_import_store(project.to_path_buf(), acacia_asset::ImportTarget::default())
        .unwrap();
    (renderer, mesh)
}

fn render_ready(renderer: &mut ViewportRenderer) -> Vec<u8> {
    let fallback = renderer.render();
    renderer
        .wait_for_pending_readback(crate::render_coordinator::TEST_CAPTURE_TIMEOUT)
        .unwrap_or(fallback)
}

#[test]
fn tool_draw_mesh_pushes_its_transformed_triangles_once_per_frame() {
    let project = tempfile::tempdir().unwrap();
    let (mut renderer, mesh) =
        renderer_with_cube(ViewportRenderer::new_without_gpu(64, 64), project.path());
    renderer.app.add_resource(CapturedToolTriangles::default());
    renderer.app.schedule.add_system_to_set(
        Phase::PreRender,
        "CaptureToolTriangles",
        capture_tool_triangles,
    );
    let world = Mat4::from_scale_rotation_translation(
        Vec3::splat(2.0),
        Quat::from_rotation_y(0.5),
        Vec3::new(1.0, 2.0, 3.0),
    );
    let tint = [0.25, 0.5, 1.0, 0.75];
    renderer.set_tool_shapes(vec![ToolShape::Mesh {
        mesh,
        world: world.to_cols_array(),
        tint,
    }]);

    for _ in 0..3 {
        renderer.render();
    }

    let cube = cube_mesh();
    let expected: Vec<_> = cube
        .indices
        .iter()
        .map(|&index| {
            let position = world.transform_point3(Vec3::from(cube.positions[index as usize]));
            ImmediateVertex::new(position.to_array(), tint)
        })
        .collect();
    assert!(!expected.is_empty());
    let frames = &renderer.app.world.resource::<CapturedToolTriangles>().0;
    assert_eq!(frames.len(), 3);
    for frame in frames {
        assert_eq!(
            frame, &expected,
            "each frame should queue the mesh's triangles once"
        );
    }
}

#[test]
fn screen_square_keeps_its_pixel_size_at_any_distance() {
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

#[test]
fn a_tool_mesh_draws_in_the_world_view() {
    let Some(gpu) = crate::viewport_world::shared_test_gpu() else {
        return;
    };
    let project = tempfile::tempdir().unwrap();
    let (mut renderer, mesh) = renderer_with_cube(
        ViewportRenderer::new_with_gpu(128, 128, gpu),
        project.path(),
    );
    let baseline = render_ready(&mut renderer);
    let (origin, direction) = renderer.ray_at(64.0, 64.0);
    let at = Vec3::from(origin) + Vec3::from(direction) * 4.0;
    renderer.set_tool_shapes(vec![ToolShape::Mesh {
        mesh,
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
