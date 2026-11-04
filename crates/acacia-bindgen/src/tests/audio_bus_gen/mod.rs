use super::*;

fn parse(source: &str) -> Result<Vec<AudioBusEntry>, AudioBusGenError> {
    parse_audio_bus_config(source, "test".to_owned())
}

fn ids(source: &str) -> Vec<(String, u32)> {
    parse(source)
        .unwrap()
        .into_iter()
        .map(|bus| (bus.name, bus.id))
        .collect()
}

fn named(entries: &[(&str, u32)]) -> Vec<(String, u32)> {
    entries
        .iter()
        .map(|(name, id)| ((*name).to_owned(), *id))
        .collect()
}

#[test]
fn parses_typed_mixer_settings_with_master_implicit_and_first() {
    let buses = parse(
        r#"
            type = "AudioMixerSettings"
            sample_rate = 48000

            [master]
            volume_db = -3.0

            [[buses]]
            name = "SFX"
            id = 7
            volume_db = -6.0

            [[buses.effects]]
            type = "Gain"

            [[buses]]
            name = "UI"
            id = 42
            parent = "Master"
        "#,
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

/// A settings file that never mentions buses runs the mixer's default buses,
/// so its constants name them; an explicit empty list leaves Master alone.
#[test]
fn settings_without_buses_generate_the_runtime_defaults() {
    assert_eq!(
        ids("type = \"AudioMixerSettings\"\n"),
        named(&[
            ("Master", 0),
            ("Music", 1),
            ("SFX", 2),
            ("Voice", 3),
            ("UI", 4)
        ])
    );
    assert_eq!(
        ids("type = \"AudioMixerSettings\"\nbuses = []\n"),
        named(&[("Master", 0)])
    );
}

#[test]
fn buses_without_an_id_take_the_next_free_one_in_document_order() {
    assert_eq!(
        ids(r#"
            [[buses]]
            name = "A"

            [[buses]]
            name = "B"
            id = 2

            [[buses]]
            name = "C"

            [[retired_buses]]
            id = 3

            [[buses]]
            name = "D"
        "#),
        named(&[("Master", 0), ("A", 1), ("B", 2), ("C", 4), ("D", 5)])
    );
}

#[test]
fn explicit_ids_are_stable_when_config_order_changes() {
    let first = parse(
        r#"
            [[buses]]
            name = "Music"
            id = 10

            [[buses]]
            name = "SFX"
            id = 20
        "#,
    )
    .unwrap();
    let second = parse(
        r#"
            [[buses]]
            name = "SFX"
            id = 20

            [[buses]]
            name = "Music"
            id = 10
        "#,
    )
    .unwrap();

    for name in ["Master", "Music", "SFX"] {
        let first_id = first.iter().find(|bus| bus.name == name).unwrap().id;
        let second_id = second.iter().find(|bus| bus.name == name).unwrap().id;
        assert_eq!(first_id, second_id, "{name} id changed");
    }
}

/// The id is the reference: a rename changes the constant's name, not its value.
#[test]
fn renaming_a_bus_keeps_its_id() {
    assert_eq!(
        ids("[[buses]]\nname = \"Score\"\nid = 10\n"),
        named(&[("Master", 0), ("Score", 10)])
    );
}

#[test]
fn rejects_missing_parent() {
    let err = parse(
        r#"
            [[buses]]
            name = "SFX"
            id = 1
            parent = "Missing"
        "#,
    )
    .unwrap_err();

    assert!(matches!(
        err,
        AudioBusGenError::MissingParent { name, parent }
            if name == "SFX" && parent == "Missing"
    ));
}

/// The runtime routes `Ambient/Forest` under `Ambient`, so that bus must exist.
#[test]
fn a_path_name_needs_the_bus_its_prefix_names() {
    let err = parse("[[buses]]\nname = \"Ambient/Forest\"\n").unwrap_err();
    assert!(matches!(
        err,
        AudioBusGenError::MissingParent { name, parent }
            if name == "Ambient/Forest" && parent == "Ambient"
    ));

    assert_eq!(
        ids("[[buses]]\nname = \"Ambient\"\n\n[[buses]]\nname = \"Ambient/Forest\"\n"),
        named(&[("Master", 0), ("Ambient", 1), ("Ambient/Forest", 2)])
    );
}

#[test]
fn rejects_cycles() {
    let err = parse(
        r#"
            [[buses]]
            name = "A"
            id = 1
            parent = "B"

            [[buses]]
            name = "B"
            id = 2
            parent = "A"
        "#,
    )
    .unwrap_err();

    assert!(matches!(err, AudioBusGenError::Cycle { .. }));
}

#[test]
fn rejects_duplicate_bus_ids() {
    let err = parse(
        r#"
            [[buses]]
            name = "Music"
            id = 1

            [[buses]]
            name = "SFX"
            id = 1
        "#,
    )
    .unwrap_err();

    assert!(matches!(err, AudioBusGenError::DuplicateBusId { id: 1 }));
}

#[test]
fn rejects_declaring_the_master_bus() {
    let err = parse("[[buses]]\nname = \"Master\"\nid = 0\n").unwrap_err();
    assert!(matches!(err, AudioBusGenError::ReservedMasterBusName));
}

#[test]
fn rejects_non_master_bus_with_reserved_zero_id() {
    let err = parse("[[buses]]\nname = \"Root\"\nid = 0\n").unwrap_err();
    assert!(matches!(
        err,
        AudioBusGenError::ReservedMasterBusId { name } if name == "Root"
    ));
}

#[test]
fn rejects_project_bus_id_outside_reserved_range() {
    let err = parse("[[buses]]\nname = \"PackageReserved\"\nid = 10000\n").unwrap_err();
    assert!(matches!(
        err,
        AudioBusGenError::BusIdOutOfProjectRange { name, id: 10000, max: PROJECT_AUDIO_BUS_ID_MAX }
            if name == "PackageReserved"
    ));
}

#[test]
fn rejects_active_bus_using_retired_id() {
    let err = parse(
        r#"
            [[retired_buses]]
            id = 2
            name = "OldSFX"

            [[buses]]
            name = "SFX"
            id = 2
        "#,
    )
    .unwrap_err();

    assert!(matches!(
        err,
        AudioBusGenError::ActiveBusUsesRetiredId { name, id: 2 } if name == "SFX"
    ));
}

#[test]
fn rejects_retired_bus_replacement_that_does_not_exist() {
    let err = parse("[[retired_buses]]\nid = 2\nreplacement = \"Missing\"\n").unwrap_err();

    assert!(matches!(
        err,
        AudioBusGenError::MissingRetiredBusReplacement { id: 2, replacement } if replacement == "Missing"
    ));
}

#[test]
fn rejects_retiring_master_bus_id() {
    let err = parse("[[retired_buses]]\nid = 0\n").unwrap_err();
    assert!(matches!(err, AudioBusGenError::RetiredMasterBusId));
}
