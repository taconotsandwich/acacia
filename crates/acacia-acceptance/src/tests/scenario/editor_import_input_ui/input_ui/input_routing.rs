use acacia_input::{InputContextDescriptor, InputResource, config::InputConfig};

use crate::scenario::reviewed_input::{ROUTING_CONFIG, action_id, drive_and_project, reviewed_routing_projection};

#[test]
fn space_to_jump_has_exact_neutral_press_held_release_frame_projection() {
    let config = InputConfig::from_asset_toml(ROUTING_CONFIG).expect("reviewed input map must parse");
    let mut input = InputResource::new();
    let prepared = input
        .prepare_asset_maps("reviewed", &config)
        .expect("reviewed asset must build publicly");
    input.apply_prepared_asset_maps(prepared);
    input
        .primary_mut()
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

#[test]
fn reviewed_input_driver_prepares_executes_and_rejects_repeated_given() {
    use std::collections::BTreeSet;

    use crate::{
        AcceptanceWorld, ClockControl, FixedTimestep, GherkinScenarioId, RandomnessControl, ReviewedInputAction,
        ReviewedInputAssertion, ReviewedInputGiven, ScenarioAdapter,
    };

    let mut metadata = super::super::super::metadata_with(
        BTreeSet::from([ScenarioAdapter::InputFrame]),
        ClockControl::Fixed(FixedTimestep::parse("1/60").unwrap()),
        RandomnessControl::None,
    );
    metadata.scenario_id = GherkinScenarioId::parse("runtime-input-frame-routing-001").unwrap();
    let (scope, _) = super::super::super::installed_constructed_scope_with_metadata(metadata);
    let mut world = AcceptanceWorld {
        scope,
        ..Default::default()
    };
    world
        .prepare_reviewed_input_given(ReviewedInputGiven::NeutralRoutingMap)
        .unwrap();
    assert!(
        world
            .prepare_reviewed_input_given(ReviewedInputGiven::NeutralRoutingMap)
            .is_err()
    );
    world
        .execute_reviewed_input_when(ReviewedInputAction::DriveReviewedFrames)
        .unwrap();
    world
        .record_reviewed_input_then(ReviewedInputAssertion::JumpPhases)
        .unwrap();
    world
        .record_reviewed_input_then(ReviewedInputAssertion::JumpEvents)
        .unwrap();
    world
        .record_reviewed_input_then(ReviewedInputAssertion::UnrelatedState)
        .unwrap();
    assert!(world.scope.complete().unwrap().is_success());
}
