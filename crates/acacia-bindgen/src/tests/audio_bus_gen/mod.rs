use super::*;

#[test]
fn parses_project_settings_bus_graph() {
    let buses = parse_audio_bus_config(
        r#"
                [[buses]]
                name = "Master"
                id = 0

                [[buses]]
                name = "SFX"
                id = 7
                parent = "Master"

                [[buses]]
                name = "UI"
                id = 42
                parent = "Master"
            "#,
        "test".to_owned(),
    )
    .unwrap();

    assert_eq!(
        buses,
        vec![
            AudioBusEntry {
                name: "Master".to_owned(),
                id: 0,
            },
            AudioBusEntry {
                name: "SFX".to_owned(),
                id: 7,
            },
            AudioBusEntry {
                name: "UI".to_owned(),
                id: 42,
            },
        ]
    );
}

#[test]
fn emits_strongly_typed_csharp_bus_ids() {
    let buses = vec![
        AudioBusEntry {
            name: "Master".to_owned(),
            id: 0,
        },
        AudioBusEntry {
            name: "SFX".to_owned(),
            id: 1,
        },
        AudioBusEntry {
            name: "Ambient/Forest".to_owned(),
            id: 2,
        },
    ];

    let csharp = emit_csharp_audio_buses(&buses, "Acacia.Game", "GameAudioBuses").unwrap();

    assert!(csharp.contains("using Acacia.Engine;"));
    assert!(csharp.contains("public static class GameAudioBuses"));
    assert!(csharp.contains("public static AudioBusId Master => new(0u);"));
    assert!(csharp.contains("public static AudioBusId Sfx => new(1u);"));
    assert!(csharp.contains("public static AudioBusId AmbientForest => new(2u);"));
    assert!(
        csharp.contains(
            "public static AudioBus AmbientForestBus => AudioMixer.GetBus(AmbientForest);"
        )
    );
}

#[test]
fn explicit_ids_are_stable_when_config_order_changes() {
    let first = parse_audio_bus_config(
        r#"
                [[buses]]
                name = "Master"
                id = 0

                [[buses]]
                name = "Music"
                id = 10
                parent = "Master"

                [[buses]]
                name = "SFX"
                id = 20
                parent = "Master"
            "#,
        "test".to_owned(),
    )
    .unwrap();
    let second = parse_audio_bus_config(
        r#"
                [[buses]]
                name = "SFX"
                id = 20
                parent = "Master"

                [[buses]]
                name = "Master"
                id = 0

                [[buses]]
                name = "Music"
                id = 10
                parent = "Master"
            "#,
        "test".to_owned(),
    )
    .unwrap();

    for name in ["Master", "Music", "SFX"] {
        let first_id = first.iter().find(|bus| bus.name == name).unwrap().id;
        let second_id = second.iter().find(|bus| bus.name == name).unwrap().id;
        assert_eq!(first_id, second_id, "{name} id changed");
    }
}

#[test]
fn rejects_duplicate_generated_properties() {
    let buses = vec![
        AudioBusEntry {
            name: "SFX".to_owned(),
            id: 0,
        },
        AudioBusEntry {
            name: "sfx".to_owned(),
            id: 1,
        },
    ];

    let err = emit_csharp_audio_buses(&buses, "Acacia.Game", "GameAudioBuses").unwrap_err();
    assert!(matches!(
        err,
        AudioBusGenError::DuplicateProperty { property } if property == "Sfx"
    ));
}

#[test]
fn rejects_missing_parent() {
    let err = parse_audio_bus_config(
        r#"
                [[buses]]
                name = "Master"
                id = 0

                [[buses]]
                name = "SFX"
                id = 1
                parent = "Missing"
            "#,
        "test".to_owned(),
    )
    .unwrap_err();

    assert!(matches!(
        err,
        AudioBusGenError::MissingParent { name, parent }
            if name == "SFX" && parent == "Missing"
    ));
}

#[test]
fn rejects_multiple_roots() {
    let err = parse_audio_bus_config(
        r#"
                [[buses]]
                name = "Master"
                id = 0

                [[buses]]
                name = "Music"
                id = 1
            "#,
        "test".to_owned(),
    )
    .unwrap_err();

    assert!(matches!(
        err,
        AudioBusGenError::InvalidRootCount { count: 2 }
    ));
}

#[test]
fn rejects_cycles() {
    let err = parse_audio_bus_config(
        r#"
                [[buses]]
                name = "Master"
                id = 0

                [[buses]]
                name = "A"
                id = 1
                parent = "B"

                [[buses]]
                name = "B"
                id = 2
                parent = "A"
            "#,
        "test".to_owned(),
    )
    .unwrap_err();

    assert!(matches!(err, AudioBusGenError::Cycle { .. }));
}

#[test]
fn rejects_missing_bus_id() {
    let err = parse_audio_bus_config(
        r#"
                [[buses]]
                name = "Master"
            "#,
        "test".to_owned(),
    )
    .unwrap_err();

    assert!(matches!(
        err,
        AudioBusGenError::MissingBusId { name } if name == "Master"
    ));
}

#[test]
fn rejects_duplicate_bus_ids() {
    let err = parse_audio_bus_config(
        r#"
                [[buses]]
                name = "Master"
                id = 0

                [[buses]]
                name = "Music"
                id = 1
                parent = "Master"

                [[buses]]
                name = "SFX"
                id = 1
                parent = "Master"
            "#,
        "test".to_owned(),
    )
    .unwrap_err();

    assert!(matches!(err, AudioBusGenError::DuplicateBusId { id: 1 }));
}

#[test]
fn rejects_missing_master_bus() {
    let err = parse_audio_bus_config(
        r#"
                [[buses]]
                name = "Root"
                id = 1
            "#,
        "test".to_owned(),
    )
    .unwrap_err();

    assert!(matches!(err, AudioBusGenError::MissingMasterBus));
}

#[test]
fn rejects_master_bus_with_nonzero_id() {
    let err = parse_audio_bus_config(
        r#"
                [[buses]]
                name = "Master"
                id = 1
            "#,
        "test".to_owned(),
    )
    .unwrap_err();

    assert!(matches!(
        err,
        AudioBusGenError::InvalidMasterBusId { id: 1 }
    ));
}

#[test]
fn rejects_non_master_bus_with_reserved_zero_id() {
    let err = parse_audio_bus_config(
        r#"
                [[buses]]
                name = "Root"
                id = 0
            "#,
        "test".to_owned(),
    )
    .unwrap_err();

    assert!(matches!(
        err,
        AudioBusGenError::ReservedMasterBusId { name } if name == "Root"
    ));
}

#[test]
fn rejects_master_bus_with_parent() {
    let err = parse_audio_bus_config(
        r#"
                [[buses]]
                name = "Root"
                id = 1

                [[buses]]
                name = "Master"
                id = 0
                parent = "Root"
            "#,
        "test".to_owned(),
    )
    .unwrap_err();

    assert!(matches!(err, AudioBusGenError::MasterBusMustBeRoot));
}

#[test]
fn rejects_project_bus_id_outside_reserved_range() {
    let err = parse_audio_bus_config(
        r#"
                [[buses]]
                name = "Master"
                id = 0

                [[buses]]
                name = "PackageReserved"
                id = 10000
                parent = "Master"
            "#,
        "test".to_owned(),
    )
    .unwrap_err();

    assert!(matches!(
        err,
        AudioBusGenError::BusIdOutOfProjectRange { name, id: 10000, max: PROJECT_AUDIO_BUS_ID_MAX }
            if name == "PackageReserved"
    ));
}

#[test]
fn retired_bus_ids_are_excluded_from_allocation() {
    let next = next_available_project_bus_id(
        r#"
                [[retired_buses]]
                id = 2
                name = "OldSFX"
                replacement = "SFX"

                [[buses]]
                name = "Master"
                id = 0

                [[buses]]
                name = "Music"
                id = 1
                parent = "Master"

                [[buses]]
                name = "SFX"
                id = 3
                parent = "Master"
            "#,
        "test".to_owned(),
    )
    .unwrap();

    assert_eq!(next, 4);
}

#[test]
fn rejects_active_bus_using_retired_id() {
    let err = parse_audio_bus_config(
        r#"
                [[retired_buses]]
                id = 2
                name = "OldSFX"

                [[buses]]
                name = "Master"
                id = 0

                [[buses]]
                name = "SFX"
                id = 2
                parent = "Master"
            "#,
        "test".to_owned(),
    )
    .unwrap_err();

    assert!(matches!(
        err,
        AudioBusGenError::ActiveBusUsesRetiredId { name, id: 2 } if name == "SFX"
    ));
}

#[test]
fn rejects_retired_bus_replacement_that_does_not_exist() {
    let err = parse_audio_bus_config(
        r#"
                [[retired_buses]]
                id = 2
                replacement = "Missing"

                [[buses]]
                name = "Master"
                id = 0
            "#,
        "test".to_owned(),
    )
    .unwrap_err();

    assert!(matches!(
        err,
        AudioBusGenError::MissingRetiredBusReplacement { id: 2, replacement } if replacement == "Missing"
    ));
}

#[test]
fn rejects_retiring_master_bus_id() {
    let err = parse_audio_bus_config(
        r#"
                [[retired_buses]]
                id = 0

                [[buses]]
                name = "Master"
                id = 0
            "#,
        "test".to_owned(),
    )
    .unwrap_err();

    assert!(matches!(err, AudioBusGenError::RetiredMasterBusId));
}
