use super::*;
use acacia_editor::{
    play::PlayViewport,
    presentation::{GameViewSize, game_view::GameViewScale},
};

fn scaled(play: &mut Play, display: f64) {
    play.app
        .world
        .resource_mut::<Windows>()
        .get_mut(PRIMARY_WINDOW_ID)
        .unwrap()
        .scale_factor = display;
    play.session(move |session| {
        if session.presentation().game_view.custom_entry(12).is_none() {
            session.upsert_game_view_custom(
                None,
                "Scaled",
                GameViewSize::Fixed {
                    width: 1024,
                    height: 512,
                },
            )?;
        }
        session.set_game_view_scale(GameViewScale::Pixels(2.0))?;
        session.presentation_mut().game_view.pan = [100.0, -60.0];
        session.set_play_viewport(PlayViewport {
            width: 1024,
            height: 512,
            scale_factor: display,
            focused: true,
        })
    });
}

#[test]
fn scaled_panned_clicks_reach_the_same_game_pixel_at_each_display_scale() {
    let mut play = Play::new();
    for display in [1.0, 2.0] {
        scaled(&mut play, display);
        let frame = play.rect("game-input");
        let point = [
            frame[0] + frame[2] / 2.0 + 40.0 / display as f32,
            frame[1] + frame[3] / 2.0 - 20.0 / display as f32,
        ];
        play.hover(point);
        play.sent();
        pointer_frame(&mut play.app, point, true);
        run_until_idle(&mut play.app);
        let sent = play.sent();
        assert!(sent.iter().any(|input| matches!(input, PlayInput::Pointer { x, y, buttons } if (*x - 532.0).abs() < 0.01 && (*y - 246.0).abs() < 0.01 && buttons.iter().any(|button| button == "LeftButton"))), "mapped input: {sent:?}");
        pointer_frame(&mut play.app, point, false);
        run_until_idle(&mut play.app);
    }
    play.finish();
}

fn middle(play: &mut Play, point: [f32; 2], held: bool) {
    let frames = play.app.world.resource_mut::<WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(
        PRIMARY_WINDOW_ID,
        point,
        if held { &["MiddleButton"] } else { &[] },
    );
    run_until_idle(&mut play.app);
}

#[test]
fn middle_drag_and_modified_wheel_pan_without_reaching_game_input_or_resizing() {
    let mut play = Play::new();
    scaled(&mut play, 1.0);
    let stage = play.rect("game-stage");
    let point = [stage[0] + stage[2] / 2.0, stage[1] + stage[3] / 2.0];
    play.hover(point);
    let before = play
        .thread
        .handle()
        .read()
        .snapshot
        .presentation
        .game_view
        .pan;
    let viewport = play
        .thread
        .handle()
        .with_session(|session| session.play_viewport())
        .unwrap();
    play.sent();
    middle(&mut play, point, true);
    middle(&mut play, [point[0] + 20.0, point[1] + 10.0], true);
    middle(&mut play, [point[0] + 20.0, point[1] + 10.0], false);
    assert_eq!(
        play.thread
            .handle()
            .read()
            .snapshot
            .presentation
            .game_view
            .pan,
        [before[0] + 20.0, before[1] + 10.0]
    );
    assert!(
        !play
            .sent()
            .iter()
            .any(|input| matches!(input, PlayInput::Pointer { .. }))
    );
    play.keys(&[("ShiftLeft", true)]);
    play.sent();
    play.wheel(point, 1.0);
    assert!(
        scrolls(play.sent()).is_empty(),
        "the editor consumes its pan gesture"
    );
    assert_eq!(
        play.thread
            .handle()
            .with_session(|session| session.play_viewport())
            .unwrap(),
        viewport
    );
    play.keys(&[("ShiftLeft", false)]);
    play.finish();
}
