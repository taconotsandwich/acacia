use super::*;

#[test]
fn arrow_then_z_reach_game_input_without_refocusing() {
    let backend = Backend::default();
    let pending = Arc::clone(&backend.pending_input);
    let mut play = Play::with(backend);
    let game = play.point("game-input");
    click_at(&mut play.app, game);
    let focused = press_focus::focused(&play.app);
    let mut input = acacia_input::InputResource::new();
    let queue = acacia_input::injection::InputQueue::install(&mut input);
    for key in ["ArrowLeft", "KeyZ"] {
        play.keys(&[(key, true)]);
        {
            let mut pending = pending.lock().unwrap();
            pending.apply_to(&input, &queue);
            pending.finish_frame();
        }
        input.poll_tick(1.0 / 60.0).unwrap();
        let held = input
            .interner
            .lookup(&format!("Keyboard/{key}"))
            .is_some_and(|id| {
                input
                    .raw_state
                    .keyboard
                    .is_held(acacia_input::ControlId(id))
            });
        assert!(
            held,
            "{key} must reach the game's held input state without another click"
        );
        assert_eq!(press_focus::focused(&play.app), focused, "{key}");
        play.keys(&[(key, false)]);
    }
    play.session(|session| session.exit_play_mode().map(|_| ()));
    click_at(&mut play.app, game);
    assert_eq!(press_focus::focused(&play.app), focused);
    play.keys(&[("Tab", true), ("Tab", false)]);
    assert_ne!(
        press_focus::focused(&play.app),
        focused,
        "outside Play, Tab leaves the Game View"
    );
    play.finish();
}
