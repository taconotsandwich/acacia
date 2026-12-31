use acacia_editor::state::Node;
use acacia_editor_host::render_coordinator::VisibleRenderers;
use acacia_rendering_editor::viewport::ViewportRenderer;

use super::*;

const LAMP: &str = "00000000-0000-0000-0000-000000000073";

/// Each move of a drag asks for frames, and every frame asked for has the
/// lighting profile read again.
#[test]
fn reading_the_profile_between_two_moves_of_a_drag_leaves_the_world_loaded() {
    crate::initialize_editor_registry();
    let mut state = EditorState::default();
    state.new_world("assets/worlds/main.acacia");
    state.set_nodes(vec![Node::new(LAMP, "Lamp")]);
    let mut session = EditorSession::from_state(state);
    let view = || Box::new(ViewportRenderer::new_without_gpu(16, 16));
    let render = RenderCoordinator::new(
        Some(VisibleRenderers {
            viewport: view(),
            asset_preview: view(),
            game_view: view(),
        }),
        0,
    );
    let mut bakes = LightingBakes::default();
    bakes.scan_profile(&mut session, &render);
    render.refresh_editor(&mut session, &[EditorRefreshHint::World]);
    let shown = || render.with_viewport_ref(|view| view.node_entity(LAMP)).flatten();
    let loaded = shown();
    assert!(loaded.is_some());
    for step in [1.0, 2.0] {
        bakes.scan_profile(&mut session, &render);
        let moved = session.set_node_transform_preview(LAMP, [step, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0], [1.0; 3]);
        assert!(moved.is_success());
        render.refresh_editor(&mut session, &moved.refresh_hints);
        assert_eq!(shown(), loaded, "the move to {step} loads the world again");
    }
}
