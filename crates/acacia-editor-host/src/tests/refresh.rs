use super::*;
use crate::render_coordinator::VisibleRenderers;
use crate::viewport_contract::ViewportRenderer;
use acacia_editor::state::EditorState;

#[test]
fn selection_refresh_updates_renderer_without_consuming_pending_frames() {
    let mut state = EditorState::default();
    state.new_world("assets/worlds/main.acacia");
    let mut session = EditorSession::from_state(state);
    let render = render();
    render.set_viewport_selection(Some("previous-document-node".into()));
    render.request_game_view(9);
    let refresh = render.refresh_editor(&mut session, &[EditorRefreshHint::Inspector]);
    assert_eq!(render.selected_viewport_node_id(), None);
    assert_eq!(refresh.snapshot.selected_node_id, "");
    let state = render.state();
    assert_eq!(state.game_view_requests, 9);
    assert!(state.viewport_requests > 0 && state.asset_preview_requests > 0);
    drop(state);
    render.shutdown();
}

#[test]
fn asset_refresh_invalidates_cached_preview_and_preserves_settling_budget() {
    let mut session = EditorSession::from_state(EditorState::default());
    let render = render();
    render.state_mut().active_asset_preview =
        Some(crate::viewport_preview_key::ViewportPreviewKey::World);
    render.refresh_editor(&mut session, &[EditorRefreshHint::Assets]);
    render.refresh_editor(&mut session, &[EditorRefreshHint::Inspector]);
    let state = render.state();
    assert!(state.active_asset_preview.is_none());
    assert_eq!(state.viewport_requests, VIEWPORT_SETTLE_FRAME_REQUESTS);
    assert_eq!(state.asset_preview_requests, VIEWPORT_SETTLE_FRAME_REQUESTS);
    drop(state);
    render.shutdown();
}

fn render() -> RenderCoordinator {
    RenderCoordinator::new(
        VisibleRenderers {
            viewport: ViewportRenderer::new(1, 1),
            asset_preview: ViewportRenderer::new(1, 1),
            game_view: ViewportRenderer::new(1, 1),
        },
        0,
    )
}
