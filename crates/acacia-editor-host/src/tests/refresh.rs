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
        Some(VisibleRenderers {
            viewport: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
            asset_preview: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
            game_view: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
        }),
        0,
    )
}

#[test]
fn closing_a_world_clears_both_renderers_without_reporting_an_error() {
    let mut state = EditorState::default();
    state.new_world("assets/worlds/main.acacia");
    state.create_node();
    let mut session = EditorSession::from_state(state);
    let node = session.to_node_file().unwrap().nodes.last().unwrap().id;
    let render = render();
    render.refresh_editor(&mut session, &[EditorRefreshHint::World]);
    #[cfg(feature = "editor-package-acacia-rendering3d")]
    assert!(
        render
            .test_views()
            .viewport
            .world()
            .expect("the rendering World View keeps a world")
            .lookup_by_id(node)
            .is_some()
    );
    let command = session.close_world_document();
    assert!(command.is_success());
    let refresh = render.refresh_editor(&mut session, &command.refresh_hints);
    assert!(!session.has_world());
    assert!(
        !refresh
            .snapshot
            .console_entries
            .iter()
            .any(|entry| entry.message.contains("reflect serialize failed"))
    );
    #[cfg(feature = "editor-package-acacia-rendering3d")]
    {
        let views = render.test_views();
        assert!(
            views
                .viewport
                .world()
                .expect("the rendering World View keeps a world")
                .lookup_by_id(node)
                .is_none()
        );
        assert!(
            views
                .game_view
                .world()
                .expect("the rendering World View keeps a world")
                .lookup_by_id(node)
                .is_none()
        );
    }
    #[cfg(not(feature = "editor-package-acacia-rendering3d"))]
    let _ = node;
    let mut key = render.state_mut().active_viewport_preview.take();
    assert!(
        !crate::viewport_preview::sync_authoring_viewport_preview(
            &session,
            &mut *render.test_views_mut().viewport,
            &mut key
        )
        .unwrap()
    );
    render.shutdown();
}
