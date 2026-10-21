use acacia_input::{config::InputConfig, InputContextDescriptor, InputResource};

use crate::scenario::reviewed_input::{
    action_id, drive_and_project, reviewed_routing_projection, ROUTING_CONFIG,
};

#[test]
fn space_to_jump_has_exact_neutral_press_held_release_frame_projection() {
    let config = InputConfig::from_toml(ROUTING_CONFIG).expect("reviewed input map must parse");
    let mut input =
        InputResource::with_config(&config).expect("reviewed input map must build publicly");
    input
        .context_stack
        .push(InputContextDescriptor {
            name: "Gameplay".to_owned(),
            priority: 0,
            map: "Gameplay".to_owned(),
            blocking: acacia_input::InputBlocking::None,
        })
        .expect("input context should fit");
    let jump = action_id(&input, "Gameplay/Jump").unwrap();
    let unrelated = action_id(&input, "Gameplay/Unrelated").unwrap();

    let actual = vec![
        drive_and_project(&mut input, &[], jump, unrelated, 1.0 / 60.0).unwrap(),
        drive_and_project(&mut input, &["Space"], jump, unrelated, 1.0 / 60.0).unwrap(),
        drive_and_project(&mut input, &["Space"], jump, unrelated, 1.0 / 60.0).unwrap(),
        drive_and_project(&mut input, &[], jump, unrelated, 1.0 / 60.0).unwrap(),
        drive_and_project(&mut input, &[], jump, unrelated, 1.0 / 60.0).unwrap(),
    ];
    let expected = reviewed_routing_projection();

    assert_eq!(
        actual, expected,
        "Space must route only to Jump on the reviewed neutral/press/held/release frames"
    );
}
