//! A tick reads the running world only for a panel that shows it.

use super::*;
use crate::render_coordinator::VisibleRenderers;
use crate::test_play_backend::{session, Backend};
use crate::viewport_contract::ViewportRenderer;
use acacia_editor::panels::{ASSET_PREVIEW, ASSET_STRUCTURE};
use std::sync::atomic::Ordering;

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

fn tick(
    render: &RenderCoordinator,
    session: &mut EditorSession,
    dock: &DockState,
) -> EditorFrameUpdate {
    let published = session.publish_snapshot();
    render.tick_visible(
        session,
        &published,
        dock,
        &ViewportInput::default(),
        EditorSurfaceMetrics {
            world: None,
            asset_preview: None,
            game_view: None,
        },
        Instant::now(),
    )
}

#[test]
fn a_tick_asks_for_no_world_while_no_panel_shows_it() {
    let backend = Backend::default();
    let snapshots = backend.snapshots.clone();
    let mut session = session(backend);
    session.enter_play_mode().unwrap();
    let render = render();
    let mut dock = DockState::new();
    dock.select_panel(ASSET_PREVIEW);
    dock.select_panel(ASSET_STRUCTURE);
    dock.toggle_panel(INSPECTOR);
    assert!(!dock.is_panel_visible(WORLD_HIERARCHY) && !dock.is_panel_visible(INSPECTOR));
    let entered = snapshots.load(Ordering::SeqCst);

    for _ in 0..3 {
        assert!(!tick(&render, &mut session, &dock).play_world_changed);
    }
    assert_eq!(
        snapshots.load(Ordering::SeqCst),
        entered,
        "no panel shows the running world"
    );

    dock.select_panel(WORLD_HIERARCHY);
    assert!(
        tick(&render, &mut session, &dock).play_world_changed,
        "a Hierarchy shown again reads the world"
    );
    tick(&render, &mut session, &dock);
    assert_eq!(
        snapshots.load(Ordering::SeqCst),
        entered + 1,
        "the editor holds the world it read"
    );
    session.exit_play_mode().unwrap();
    render.shutdown();
}
