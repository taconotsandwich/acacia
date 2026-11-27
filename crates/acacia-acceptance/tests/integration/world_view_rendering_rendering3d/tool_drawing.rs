use acacia_editor_host::viewport_contract::ToolShape;
use acacia_rendering_editor::viewport::ViewportRenderer;
use acacia_rendering_editor::viewport::test_support::tool_drawing::render_ready;
use acacia_rendering_editor::viewport::test_support::tool_drawing::renderer_with_cube;
use glam::Mat4;
use glam::Vec3;

#[test]
fn a_tool_mesh_draws_in_the_world_view() {
    let Some(gpu) = acacia_rendering_editor::viewport_world::shared_test_gpu() else {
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
