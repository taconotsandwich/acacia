use acacia_ecs::{
    system::param::{Res, ResMut},
    Phase, Resource,
};

use super::*;

#[derive(Debug, Default, PartialEq)]
struct Sample {
    frame: u64,
    down: [bool; 3],
    held: [bool; 3],
    up: [bool; 3],
    text: String,
    delta: [f32; 2],
    scroll: [f32; 2],
}

#[derive(Default)]
struct ObservedInput(Vec<Sample>);
impl Resource for ObservedInput {}

fn observe_input(input: Res<InputResource>, mut observed: ResMut<ObservedInput>) {
    let key = ControlId(input.interner.lookup("Keyboard/KeyA").unwrap());
    let mouse = ControlId(input.interner.lookup("Mouse/LeftButton").unwrap());
    let south = ControlId(input.interner.lookup("Gamepad/South").unwrap());
    let keyboard = &input.raw_state.keyboard;
    let pointer = &input.raw_state.mouse;
    let pad = input
        .raw_state
        .gamepads
        .iter()
        .find(|pad| pad.device_id == DeviceId(7))
        .unwrap();
    observed.0.push(Sample {
        frame: input.frame,
        down: [
            keyboard.is_down(key),
            pointer.is_down(mouse),
            pad.is_down(south),
        ],
        held: [
            keyboard.is_held(key),
            pointer.is_held(mouse),
            pad.is_held(south),
        ],
        up: [keyboard.is_up(key), pointer.is_up(mouse), pad.is_up(south)],
        text: keyboard.text_this_frame().to_owned(),
        delta: pointer.delta,
        scroll: pointer.scroll_delta,
    });
}

#[test]
fn play_input_edges_reach_game_systems_for_exactly_one_frame() {
    let mut backend = input_backend();
    {
        let app = &mut backend.session.as_mut().unwrap().app;
        app.add_resource(ObservedInput::default());
        app.add_system(Phase::Update, observe_input);
        // Typed text reaches the game while a text session holds text input.
        app.world
            .resource_mut::<InputResource>()
            .set_text_input_claimed(true);
    }
    backend
        .send_input(PlayInput::Keys(vec!["KeyA".into()]))
        .unwrap();
    backend
        .send_input(PlayInput::Pointer {
            x: 10.0,
            y: 20.0,
            buttons: vec!["LeftButton".into()],
        })
        .unwrap();
    backend
        .send_input(gamepad(7, "South", PlayGamepadValue::Button(true)))
        .unwrap();
    backend.send_input(PlayInput::Text("a".into())).unwrap();
    backend
        .send_input(PlayInput::Scroll { x: 0.0, y: 1.0 })
        .unwrap();
    backend.step(1).unwrap();
    backend.step(2).unwrap();
    backend.send_input(PlayInput::Keys(Vec::new())).unwrap();
    backend
        .send_input(PlayInput::Pointer {
            x: 10.0,
            y: 20.0,
            buttons: Vec::new(),
        })
        .unwrap();
    backend
        .send_input(gamepad(7, "South", PlayGamepadValue::Button(false)))
        .unwrap();
    backend.step(1).unwrap();
    backend.step(1).unwrap();

    let observed = backend
        .session
        .as_ref()
        .unwrap()
        .app
        .world
        .resource::<ObservedInput>();
    assert_eq!(
        observed.0,
        [
            Sample {
                frame: 1,
                down: [true; 3],
                held: [true; 3],
                text: "a".into(),
                delta: [10.0, 20.0],
                scroll: [0.0, 1.0],
                ..Sample::default()
            },
            Sample {
                frame: 2,
                held: [true; 3],
                ..Sample::default()
            },
            Sample {
                frame: 3,
                held: [true; 3],
                ..Sample::default()
            },
            Sample {
                frame: 4,
                up: [true; 3],
                ..Sample::default()
            },
            Sample {
                frame: 5,
                ..Sample::default()
            },
        ]
    );
    drop(observed);
    backend.exit().unwrap();
}
