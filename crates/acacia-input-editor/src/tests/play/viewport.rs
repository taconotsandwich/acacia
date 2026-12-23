//! The Game View's scale factor and focus, as the play world's window reports
//! them; focus leaving reaches the window's input frame with the play input.

use acacia_editor_play::PlayViewport;
use acacia_editor_runtime::test_support::two_root_world;
use acacia_window::{PRIMARY_WINDOW_ID, WindowInputFrames, WindowState, Windows};

use super::*;

/// What the play world reports about its window: the primary window's scale
/// factor and focus, whether the application holds focus, and whether the
/// window's input frame saw focus leave this frame.
#[derive(Debug, PartialEq)]
struct WindowFacts {
    scale_factor: f64,
    focused: bool,
    application_focused: bool,
    focus_lost: bool,
}

fn window_facts(backend: &RuntimePlayBackend) -> WindowFacts {
    let world = backend.play_session().unwrap().world();
    let state = world.resource::<WindowState>();
    let windows = world.resource::<Windows>();
    let primary = windows.primary().unwrap();
    assert_eq!(
        (primary.scale_factor, primary.focused),
        (state.scale_factor, state.focused),
        "the window list and the primary window must agree"
    );
    WindowFacts {
        scale_factor: state.scale_factor,
        focused: state.focused,
        application_focused: world
            .get_resource::<acacia_app::ApplicationFocus>()
            .is_some_and(|focus| focus.focused()),
        focus_lost: world
            .resource::<WindowInputFrames>()
            .get(PRIMARY_WINDOW_ID)
            .is_some_and(|frame| frame.focus_lost()),
    }
}

#[test]
fn play_window_reports_the_game_views_scale_factor_and_focus() {
    crate::initialize_editor_registry();
    let game_view = PlayViewport {
        width: 640,
        height: 360,
        scale_factor: 2.0,
        focused: true,
    };
    let project = acacia_editor_runtime::test_support::TestProjectDir::new();
    let mut backend = RuntimePlayBackend::new(&[]);
    backend.set_viewport(game_view).unwrap();
    backend
        .enter(PlaySessionStart::new(&two_root_world(), project.path()))
        .unwrap();
    backend.step(1).unwrap();
    assert_eq!(
        window_facts(&backend),
        WindowFacts {
            scale_factor: 2.0,
            focused: true,
            application_focused: true,
            focus_lost: false,
        }
    );

    backend
        .set_viewport(PlayViewport {
            focused: false,
            ..game_view
        })
        .unwrap();
    backend.step(1).unwrap();
    assert_eq!(
        window_facts(&backend),
        WindowFacts {
            scale_factor: 2.0,
            focused: false,
            application_focused: false,
            focus_lost: true,
        }
    );
    backend.exit().unwrap();
}
