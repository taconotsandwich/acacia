use super::*;
use crate::render_coordinator::VisibleRenderers;
use crate::test_support::world_view::TestWorldView;
use acacia_editor::state::EditorState;

#[test]
fn selection_refresh_updates_renderer_without_consuming_pending_frames() {
    crate::initialize_editor_registry();
    let mut state = EditorState::default();
    state.new_world("assets/worlds/main.acacia");
    let mut session = EditorSession::from_state(state);
    let render = render();
    render.set_viewport_selection(&["previous-document-node".to_string()]);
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
fn selection_refresh_mirrors_every_selected_node_with_the_active_node_last() {
    crate::initialize_editor_registry();
    let mut state = EditorState::default();
    state.new_world("assets/worlds/main.acacia");
    for _ in 0..3 {
        state.create_node();
    }
    let mut session = EditorSession::from_state(state);
    let ids: Vec<String> = session.snapshot().nodes.iter().map(|node| node.id.clone()).collect();
    let (first, second, third) = (
        ids[ids.len() - 3].clone(),
        ids[ids.len() - 2].clone(),
        ids[ids.len() - 1].clone(),
    );
    let render = render();
    let command = session.select_nodes(&[second.clone(), first.clone(), third.clone()]);
    render.refresh_editor(&mut session, &command.refresh_hints);
    assert_eq!(session.snapshot().selected_node_id, second);
    assert_eq!(
        render.viewport_selection(),
        vec![first.clone(), third.clone(), second.clone()]
    );
    assert_eq!(render.selected_viewport_node_id(), Some(second));

    let command = session.select_nodes(&[]);
    render.refresh_editor(&mut session, &command.refresh_hints);
    assert!(render.viewport_selection().is_empty());
    assert_eq!(render.selected_viewport_node_id(), None);
    render.shutdown();
}

#[test]
fn asset_refresh_invalidates_cached_preview_and_preserves_settling_budget() {
    crate::initialize_editor_registry();
    let mut session = EditorSession::from_state(EditorState::default());
    let render = render();
    render.state_mut().active_asset_preview = Some(crate::viewport_preview_key::ViewportPreviewKey::World);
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
            viewport: Box::new(TestWorldView::new(1, 1)),
            asset_preview: Box::new(TestWorldView::new(1, 1)),
            game_view: Box::new(TestWorldView::new(1, 1)),
        }),
        0,
    )
}

#[test]
fn a_world_refresh_that_reflects_the_world_builds_one_snapshot() {
    crate::initialize_editor_registry();
    let mut state = EditorState::default();
    state.new_world("assets/worlds/main.acacia");
    state.create_node();
    let mut session = EditorSession::from_state(state);
    let render = render();
    let builds = EditorSession::snapshot_builds();

    let refresh = render.refresh_editor(&mut session, &[EditorRefreshHint::World]);

    assert_eq!(EditorSession::snapshot_builds(), builds + 1);
    assert_eq!(refresh.hints, [EditorRefreshHint::World]);
    assert!(refresh.snapshot == session.snapshot(), "the snapshot shows the session");
    render.shutdown();
}

#[test]
fn a_world_refresh_that_fails_to_reflect_shows_the_failure_it_reported() {
    crate::initialize_editor_registry();
    let mut state = EditorState::default();
    state.new_world("assets/worlds/main.acacia");
    let mut orphan = acacia_editor::state::Node::new(uuid::Uuid::from_u128(2).to_string(), "Orphan");
    orphan.parent_id = Some(uuid::Uuid::from_u128(3).to_string());
    state.set_nodes(vec![
        acacia_editor::state::Node::new(uuid::Uuid::from_u128(1).to_string(), "Root"),
        orphan,
    ]);
    let mut session = EditorSession::from_state(state);
    let render = render();

    let refresh = render.refresh_editor(&mut session, &[EditorRefreshHint::World]);

    assert_eq!(refresh.hints, [EditorRefreshHint::World, EditorRefreshHint::Console]);
    assert!(
        refresh
            .snapshot
            .console_entries
            .iter()
            .any(|entry| entry.message.contains("reflect serialize failed"))
    );
    assert!(refresh.snapshot == session.snapshot(), "the snapshot shows the session");
    render.shutdown();
}

#[test]
fn closing_a_world_clears_both_renderers_without_reporting_an_error() {
    crate::initialize_editor_registry();
    let mut state = EditorState::default();
    state.new_world("assets/worlds/main.acacia");
    state.create_node();
    let mut session = EditorSession::from_state(state);
    let node = session.to_node_file().unwrap().nodes.last().unwrap().id;
    let render = render();
    render.refresh_editor(&mut session, &[EditorRefreshHint::World]);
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
