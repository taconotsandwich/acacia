use crate::config::InputConfig;
use crate::fixed::{FixedActionSample, FixedFrameSample};
use crate::{ControlPathInterner, InputButtonState, InputMapFrame, InputValue, InputValueKind};
use acacia_core::Vector2;

#[crate::script::controls("PlayerControls.acaciadata", layouts = ["TestPad.acaciadata"])]
struct PlayerControls;

#[test]
fn controls_macro_ids_match_the_runtime_ids() {
    let config = InputConfig::from_asset_toml(include_str!("PlayerControls.acaciadata")).unwrap();
    let (runtime, _, _) = config.build(&mut ControlPathInterner::new()).unwrap();
    let action = |map: &str, name: &str| runtime.maps[map].actions[name].action_id;

    let gameplay = PlayerControls::GAMEPLAY;
    assert_eq!(player_controls::Gameplay::MAP.id(), runtime.maps["Gameplay"].map_id);
    assert_eq!(gameplay.r#move.id(), action("Gameplay", "Move"));
    assert_eq!(gameplay.jump.id(), action("Gameplay", "Jump"));
    assert_eq!(gameplay.throttle.id(), action("Gameplay", "Throttle"));
    assert_eq!(gameplay.jump.path(), "Gameplay/Jump");
    assert_eq!(
        <player_controls::GameplayFrame as InputMapFrame>::MAP,
        runtime.maps["Gameplay"].map_id
    );

    assert_eq!(player_controls::Menu::MAP.id(), runtime.maps["Menu"].map_id);
    assert_eq!(PlayerControls::MENU.back.id(), action("Menu", "Back"));
    assert_eq!(
        <player_controls::MenuFrame as InputMapFrame>::MAP,
        runtime.maps["Menu"].map_id
    );

    assert_eq!(player_controls::Debug::MAP.id(), runtime.maps["Debug"].map_id);
    assert_eq!(PlayerControls::DEBUG.raw.id(), action("Debug", "Raw"));
}

#[test]
fn controls_macro_handles_name_their_declared_value_types() {
    let gameplay = PlayerControls::GAMEPLAY;
    assert_eq!(gameplay.r#move.value_type().kind(), InputValueKind::Vector2);
    assert_eq!(gameplay.jump.value_type().name(), "Button");
    assert_eq!(gameplay.throttle.value_type().kind(), InputValueKind::Axis);
    assert_eq!(PlayerControls::DEBUG.raw.value_type().kind(), InputValueKind::None);
    assert_eq!(PlayerControls::DEBUG.raw.value_type().name(), "Value");
    assert_eq!(gameplay.jump.untyped().id(), gameplay.jump.id());
}

#[test]
fn controls_macro_frame_reads_typed_values() {
    let gameplay = PlayerControls::GAMEPLAY;
    let jump = InputButtonState {
        is_pressed: true,
        was_pressed: true,
        was_released: false,
        press_count: 1,
    };
    let sample = FixedFrameSample {
        tick: 7,
        actions: vec![
            FixedActionSample {
                action: gameplay.r#move.id(),
                value: InputValue::Vector2(Vector2::new(0.5, -1.0)),
                button: InputButtonState::default(),
            },
            FixedActionSample {
                action: gameplay.jump.id(),
                value: InputValue::Button(true),
                button: jump.clone(),
            },
        ],
        overrun: false,
    };

    assert_eq!(
        player_controls::GameplayFrame::from_sample(&sample),
        player_controls::GameplayFrame {
            tick: 7,
            r#move: [0.5, -1.0],
            jump,
            throttle: 0.0,
        }
    );
}
