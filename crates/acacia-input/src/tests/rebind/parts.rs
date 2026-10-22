use super::*;

const ALL_PARTS: [InputCompositePart; 9] = [
    InputCompositePart::None,
    InputCompositePart::Up,
    InputCompositePart::Down,
    InputCompositePart::Left,
    InputCompositePart::Right,
    InputCompositePart::Negative,
    InputCompositePart::Positive,
    InputCompositePart::Modifier,
    InputCompositePart::Modifier2,
];

fn sources() -> Vec<(BindingSource, Vec<InputCompositePart>)> {
    use InputCompositePart as Part;

    vec![
        (
            BindingSource::Simple {
                path: "Keyboard/Space".into(),
            },
            vec![Part::None],
        ),
        (
            BindingSource::Composite(CompositeBinding::Directions {
                up: "Keyboard/KeyW".into(),
                down: "Keyboard/KeyS".into(),
                left: "Keyboard/KeyA".into(),
                right: "Keyboard/KeyD".into(),
            }),
            vec![Part::Up, Part::Down, Part::Left, Part::Right],
        ),
        (
            BindingSource::Composite(CompositeBinding::TwoKey {
                negative: "Keyboard/KeyQ".into(),
                positive: "Keyboard/KeyE".into(),
            }),
            vec![Part::Negative, Part::Positive],
        ),
        (
            BindingSource::Composite(CompositeBinding::OneModifier {
                modifier: "Keyboard/ShiftLeft".into(),
                binding: "Keyboard/KeyF".into(),
            }),
            vec![Part::None, Part::Modifier],
        ),
        (
            BindingSource::Composite(CompositeBinding::TwoModifier {
                modifier1: "Keyboard/ControlLeft".into(),
                modifier2: "Keyboard/ShiftLeft".into(),
                binding: "Keyboard/KeyZ".into(),
            }),
            vec![Part::None, Part::Modifier, Part::Modifier2],
        ),
    ]
}

fn source_shape(source: &BindingSource) -> &'static str {
    match source {
        BindingSource::Simple { .. } => "Simple",
        BindingSource::Usage { .. } => "Usage",
        BindingSource::Composite(CompositeBinding::Directions { .. }) => "Directions",
        BindingSource::Composite(CompositeBinding::TwoKey { .. }) => "TwoKey",
        BindingSource::Composite(CompositeBinding::OneModifier { .. }) => "OneModifier",
        BindingSource::Composite(CompositeBinding::TwoModifier { .. }) => "TwoModifier",
    }
}

#[test]
fn each_part_reads_the_matching_authored_field() {
    let expected: &[&[&str]] = &[
        &["Keyboard/Space"],
        &[
            "Keyboard/KeyW",
            "Keyboard/KeyS",
            "Keyboard/KeyA",
            "Keyboard/KeyD",
        ],
        &["Keyboard/KeyQ", "Keyboard/KeyE"],
        &["Keyboard/KeyF", "Keyboard/ShiftLeft"],
        &[
            "Keyboard/KeyZ",
            "Keyboard/ControlLeft",
            "Keyboard/ShiftLeft",
        ],
    ];

    for ((source, supported), expected) in sources().into_iter().zip(expected) {
        assert_eq!(supported.len(), expected.len());
        for (part, expected) in supported.into_iter().zip(expected.iter().copied()) {
            assert_eq!(path(&source, part), Some(expected), "{part:?}");
        }
    }
}

#[test]
fn every_supported_part_replaces_only_its_path_and_preserves_the_composite() {
    for (source, supported) in sources() {
        assert_eq!(parts(&source), supported.as_slice());

        for selected in supported.iter().copied() {
            let mut changed = source.clone();
            replace_path(&mut changed, selected, "Gamepad/ButtonSouth").unwrap();

            assert_eq!(source_shape(&changed), source_shape(&source));
            assert_eq!(parts(&changed), supported.as_slice());
            for part in supported.iter().copied() {
                let expected = if part == selected {
                    Some("Gamepad/ButtonSouth")
                } else {
                    path(&source, part)
                };
                assert_eq!(
                    path(&changed, part),
                    expected,
                    "{part:?} after {selected:?}"
                );
            }
        }
    }
}

#[test]
fn unsupported_parts_are_rejected_without_mutating_any_path() {
    for (source, supported) in sources() {
        for unsupported in ALL_PARTS {
            if supported.contains(&unsupported) {
                continue;
            }
            let mut unchanged = source.clone();
            assert_eq!(path(&unchanged, unsupported), None);
            assert!(replace_path(&mut unchanged, unsupported, "Keyboard/Escape").is_err());
            assert_eq!(source_shape(&unchanged), source_shape(&source));
            assert_eq!(parts(&unchanged), supported.as_slice());
            for part in supported.iter().copied() {
                assert_eq!(path(&unchanged, part), path(&source, part));
            }
        }
    }
}

#[test]
fn modifier_parts_target_the_modifier_fields_and_none_targets_the_binding() {
    use InputCompositePart as Part;

    let mut source = BindingSource::Composite(CompositeBinding::TwoModifier {
        modifier1: "Keyboard/ControlLeft".into(),
        modifier2: "Keyboard/ShiftLeft".into(),
        binding: "Keyboard/KeyZ".into(),
    });
    assert_eq!(path(&source, Part::Modifier), Some("Keyboard/ControlLeft"));
    assert_eq!(path(&source, Part::Modifier2), Some("Keyboard/ShiftLeft"));
    assert_eq!(path(&source, Part::None), Some("Keyboard/KeyZ"));

    replace_path(&mut source, Part::Modifier2, "Keyboard/AltLeft").unwrap();
    assert!(matches!(
        source,
        BindingSource::Composite(CompositeBinding::TwoModifier {
            ref modifier1,
            ref modifier2,
            ref binding,
        }) if modifier1 == "Keyboard/ControlLeft"
            && modifier2 == "Keyboard/AltLeft"
            && binding == "Keyboard/KeyZ"
    ));
}

#[test]
fn persistence_names_are_exact_and_the_main_path_has_no_suffix() {
    assert_eq!(InputCompositePart::default(), InputCompositePart::None);
    assert_eq!(part_name(InputCompositePart::None), None);
    assert_eq!(parse_part("None"), Some(InputCompositePart::None));
    for part in ALL_PARTS.into_iter().skip(1) {
        let name = part_name(part).unwrap();
        assert_eq!(parse_part(name), Some(part));
    }
    for invalid in [
        "",
        "up",
        "UP",
        "Modifier1",
        "modifier2",
        " Up",
        "Up ",
        "Main",
    ] {
        assert_eq!(parse_part(invalid), None, "{invalid:?}");
    }
}
