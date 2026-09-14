use super::*;
use crate::render_coordinator::VisibleRenderers;
use crate::test_play_backend::{session, Backend};
use crate::viewport_contract::ViewportRenderer;
use acacia_editor::panels::{GAME_VIEW, VIEWPORT};
use acacia_editor::play::PlaySessionState;

fn controller(backend: Backend) -> PlayPresentation {
    let render = RenderCoordinator::new(
        VisibleRenderers {
            viewport: ViewportRenderer::new(1, 1),
            asset_preview: ViewportRenderer::new(1, 1),
            game_view: ViewportRenderer::new(1, 1),
        },
        0,
    );
    let dock = Rc::new(RefCell::new(DockState::new()));
    dock.borrow_mut().select_panel(VIEWPORT);
    PlayPresentation::new(&Rc::new(RefCell::new(session(backend))), &render, &dock)
}

#[test]
fn play_actions_share_lifecycle_renderer_and_dock_effects() {
    let play = controller(Backend::default());
    assert!(play.apply(None, PlayAction::Step).is_err());
    assert!(play.enter(None).unwrap().is_success());
    assert_eq!(play.status().state, PlaySessionState::Playing);
    assert!(play.dock().borrow().is_game_view_visible());
    assert!(play.apply(None, PlayAction::Enter).is_err());
    assert!(play.status().backend_active);
    assert_eq!(play.toggle_pause().unwrap().state, PlaySessionState::Paused);
    assert_eq!(
        play.apply(None, PlayAction::Step).unwrap().state,
        PlaySessionState::Paused
    );
    assert!(play.step(None, 3).unwrap().is_success());
    assert_eq!(
        play.toggle_pause().unwrap().state,
        PlaySessionState::Playing
    );
    // The application API can step while playing; the toolbar step is paused-only.
    assert!(play.step(None, 2).unwrap().is_success());
    assert!(play.apply(None, PlayAction::Step).is_err());
    play.dock().borrow_mut().select_panel(VIEWPORT);
    assert!(play.exit().unwrap().is_success());
    assert!(!play.status().backend_active);
    assert!(play.dock().borrow().is_viewport_visible());
    assert_eq!(
        play.apply(None, PlayAction::Stop).unwrap().state,
        PlaySessionState::Stopped
    );
    assert!(play.enter(None).unwrap().is_success());
    assert!(play.dock().borrow().is_panel_mounted(GAME_VIEW));
    play.exit().unwrap();
    play.render.shutdown();
}

#[test]
fn failed_enter_and_backend_death_leave_no_active_backend() {
    let play = controller(Backend {
        fail_enter: true,
        ..Default::default()
    });
    assert!(play
        .enter(None)
        .unwrap_err()
        .to_string()
        .contains("entry callback failed"));
    assert!(!play.status().backend_active);
    assert!(play.status().state.can_enter());
    assert!(play.dock().borrow().is_viewport_visible());
    play.render.shutdown();

    let play = controller(Backend {
        fail_step: true,
        ..Default::default()
    });
    play.enter(None).unwrap();
    play.pause().unwrap();
    assert!(play.apply(None, PlayAction::Step).is_err());
    assert!(!play.status().backend_active);
    assert!(play.status().state.can_enter());
    play.render.shutdown();
}
