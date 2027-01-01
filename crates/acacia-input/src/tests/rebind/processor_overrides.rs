use super::*;
use acacia_core::Vector2;

fn binding(processors: Vec<Processor>) -> Binding {
    Binding {
        id: None,
        source: crate::mapping::BindingSource::Simple {
            path: "Gamepad/LeftStick".into(),
        },
        scheme: String::new(),
        processors,
        interaction: None,
    }
}

fn applied(overrides: InputProcessorOverrides, kind: InputValueKind, processors: Vec<Processor>) -> Vec<Processor> {
    let mut binding = binding(processors);
    overrides.apply(&kind, &mut binding);
    binding.processors
}

#[test]
fn defaults_scale_by_one_and_change_nothing_else() {
    let overrides = InputProcessorOverrides::default();
    assert_eq!(overrides.scale, Vector2::ONE);
    assert!(!overrides.invert_x && !overrides.invert_y);
    assert_eq!(overrides.deadzone, None);
    assert!(overrides.fits());
    let authored = vec![Processor::Deadzone(0.25), Processor::Normalize];
    assert_eq!(
        applied(overrides, InputValueKind::Axis, authored),
        [Processor::Deadzone(0.25), Processor::Normalize, Processor::Scale(1.0)]
    );
}

#[test]
fn an_axis_takes_one_signed_scale_after_its_authored_chain() {
    let overrides = InputProcessorOverrides {
        scale: Vector2::new(2.0, 8.0),
        invert_x: true,
        invert_y: true,
        deadzone: None,
    };
    assert_eq!(
        applied(overrides, InputValueKind::Axis, vec![Processor::Clamp(0.5)]),
        [Processor::Clamp(0.5), Processor::Scale(-2.0)]
    );
    let upright = InputProcessorOverrides {
        invert_x: false,
        ..overrides
    };
    assert_eq!(
        applied(upright, InputValueKind::Axis, Vec::new()),
        [Processor::Scale(2.0)]
    );
}

#[test]
fn a_vector2_takes_a_signed_scale_per_component_after_its_authored_chain() {
    let overrides = InputProcessorOverrides {
        scale: Vector2::new(0.5, 0.25),
        invert_x: false,
        invert_y: true,
        deadzone: None,
    };
    assert_eq!(
        applied(overrides, InputValueKind::Vector2, vec![Processor::Normalize]),
        [Processor::Normalize, Processor::ScaleVector2 { x: 0.5, y: -0.25 }]
    );
    let mirrored = InputProcessorOverrides {
        invert_x: true,
        invert_y: false,
        ..overrides
    };
    assert_eq!(
        applied(mirrored, InputValueKind::Vector2, Vec::new()),
        [Processor::ScaleVector2 { x: -0.5, y: 0.25 }]
    );
}

#[test]
fn other_value_kinds_take_no_scale() {
    let overrides = InputProcessorOverrides {
        scale: Vector2::splat(3.0),
        invert_x: true,
        invert_y: true,
        deadzone: Some(0.5),
    };
    for kind in [
        InputValueKind::Button,
        InputValueKind::Vector3,
        InputValueKind::Quaternion,
        InputValueKind::Custom("Pad".into()),
    ] {
        assert_eq!(
            applied(
                overrides,
                kind.clone(),
                vec![Processor::Deadzone(0.25), Processor::Threshold(0.5)]
            ),
            [Processor::Deadzone(0.5), Processor::Threshold(0.5)],
            "{kind:?}"
        );
    }
}

#[test]
fn a_deadzone_replaces_each_authored_inner_bound_in_place() {
    let overrides = InputProcessorOverrides {
        deadzone: Some(0.5),
        ..Default::default()
    };
    assert_eq!(
        applied(
            overrides,
            InputValueKind::Button,
            vec![
                Processor::StickDeadzone { min: 0.125, max: 0.75 },
                Processor::Scale(2.0),
                Processor::Deadzone(0.25),
            ]
        ),
        [
            Processor::StickDeadzone { min: 0.5, max: 0.75 },
            Processor::Scale(2.0),
            Processor::Deadzone(0.5),
        ]
    );
    assert!(applied(overrides, InputValueKind::Button, Vec::new()).is_empty());
}

#[test]
fn a_deadzone_reaching_the_outer_bound_moves_it_to_one() {
    for (deadzone, max) in [(0.5, 0.5), (0.75, 0.5)] {
        let overrides = InputProcessorOverrides {
            deadzone: Some(deadzone),
            ..Default::default()
        };
        assert_eq!(
            applied(
                overrides,
                InputValueKind::Button,
                vec![Processor::StickDeadzone { min: 0.25, max }]
            ),
            [Processor::StickDeadzone {
                min: deadzone,
                max: 1.0
            }]
        );
    }
}

#[test]
fn scales_must_be_finite_and_positive_and_a_deadzone_below_one() {
    let with = |scale: Vector2, deadzone: Option<f32>| InputProcessorOverrides {
        scale,
        invert_x: false,
        invert_y: false,
        deadzone,
    };
    for scale in [
        Vector2::new(0.0, 1.0),
        Vector2::new(1.0, 0.0),
        Vector2::new(-1.0, 1.0),
        Vector2::new(1.0, -1.0),
        Vector2::new(f32::NAN, 1.0),
        Vector2::new(1.0, f32::INFINITY),
    ] {
        assert!(!with(scale, None).fits(), "{scale:?}");
    }
    for deadzone in [-0.25, 1.0, 1.5, f32::NAN] {
        assert!(!with(Vector2::ONE, Some(deadzone)).fits(), "{deadzone}");
    }
    for deadzone in [0.0, 0.5, 0.999] {
        assert!(with(Vector2::new(0.001, 100.0), Some(deadzone)).fits(), "{deadzone}");
    }
}
