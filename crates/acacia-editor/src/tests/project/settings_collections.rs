// Lists and records of project settings, edited by path.

/// A project with an `audio_buses` settings category holding a list of
/// records.
fn state_with_bus_settings() -> (tempfile::TempDir, EditorState, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let mut state = EditorState::default();
    state.set_project("Sample", temp.path().to_string_lossy().to_string(), "ready");
    let bus = field(
        "bus",
        SettingsFieldType::Record {
            fields: vec![
                field("name", SettingsFieldType::String, None),
                field(
                    "volume_db",
                    SettingsFieldType::Float,
                    Some(SettingsRange {
                        min: -80.0,
                        max: 12.0,
                    }),
                ),
            ],
        },
        None,
    );
    let buses = SettingsCategory::new(
        "audio_buses",
        "Audio Buses",
        SettingsSchema {
            sections: vec![SettingsSection {
                title: "Mixer".to_string(),
                fields: vec![
                    field(
                        "buses",
                        SettingsFieldType::List {
                            element: Box::new(bus),
                        },
                        None,
                    ),
                    field("master_db", SettingsFieldType::Float, None),
                ],
            }],
        },
    );
    state.set_settings_categories(vec![buses]);
    let path = settings_path(temp.path(), "audio_buses");
    (temp, state, path)
}

fn bus_settings(path: &Path) -> acacia_binary::Table {
    toml::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn bus(path: &Path, index: usize) -> acacia_binary::Table {
    bus_settings(path)["buses"].as_array().unwrap()[index]
        .as_table()
        .unwrap()
        .clone()
}

#[test]
fn a_settings_list_of_records_takes_elements_and_nested_values() {
    let (_temp, mut state, path) = state_with_bus_settings();

    edit_project_setting_list_journaled(
        &mut state,
        "audio_buses/buses",
        crate::state::ComponentArrayOp::Insert,
    )
    .unwrap();
    edit_project_setting_list_journaled(
        &mut state,
        "audio_buses/buses",
        crate::state::ComponentArrayOp::Insert,
    )
    .unwrap();
    assert_eq!(bus(&path, 1)["name"].as_str(), Some(""));
    assert_eq!(bus(&path, 1)["volume_db"].as_float(), Some(0.0));

    set_project_setting_journaled(&mut state, "audio_buses/buses[0].name", "Music").unwrap();
    set_project_setting_journaled(&mut state, "audio_buses/buses[1].name", "Effects").unwrap();
    set_project_setting_journaled(&mut state, "audio_buses/buses[1].volume_db", "40").unwrap();
    assert_eq!(bus(&path, 1)["volume_db"].as_float(), Some(12.0));

    let before = std::fs::read(&path).unwrap();
    let moved = edit_project_setting_list_journaled(
        &mut state,
        "audio_buses/buses",
        crate::state::ComponentArrayOp::Move { from: 1, to: 0 },
    )
    .unwrap();
    assert_eq!(bus(&path, 0)["name"].as_str(), Some("Effects"));
    assert_eq!(bus(&path, 1)["name"].as_str(), Some("Music"));
    moved.undo().unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), before);

    edit_project_setting_list_journaled(
        &mut state,
        "audio_buses/buses",
        crate::state::ComponentArrayOp::Remove(0),
    )
    .unwrap();
    assert_eq!(bus_settings(&path)["buses"].as_array().unwrap().len(), 1);
    assert_eq!(bus(&path, 0)["name"].as_str(), Some("Effects"));
}

#[test]
fn settings_paths_outside_the_schema_or_the_file_are_refused() {
    let (_temp, mut state, path) = state_with_bus_settings();
    edit_project_setting_list_journaled(
        &mut state,
        "audio_buses/buses",
        crate::state::ComponentArrayOp::Insert,
    )
    .unwrap();
    let before = std::fs::read(&path).unwrap();

    let error =
        set_project_setting_journaled(&mut state, "audio_buses/buses[0].pitch", "1").unwrap_err();
    assert!(
        matches!(error, EditorProjectError::UnknownSettingsField { .. }),
        "{error}"
    );
    let error =
        set_project_setting_journaled(&mut state, "audio_buses/buses[3].name", "Lost").unwrap_err();
    assert!(
        matches!(error, EditorProjectError::InvalidSettingsFieldValue { .. }),
        "{error}"
    );
    let error = set_project_setting_journaled(&mut state, "audio_buses/buses", "x").unwrap_err();
    assert!(
        matches!(error, EditorProjectError::InvalidSettingsFieldValue { .. }),
        "{error}"
    );
    let error = edit_project_setting_list_journaled(
        &mut state,
        "audio_buses/master_db",
        crate::state::ComponentArrayOp::Insert,
    )
    .unwrap_err();
    assert!(
        matches!(error, EditorProjectError::InvalidSettingsFieldValue { .. }),
        "{error}"
    );
    assert_eq!(std::fs::read(&path).unwrap(), before);
}

fn insert_bus(state: &mut EditorState) {
    edit_project_setting_list_journaled(
        state,
        "audio_buses/buses",
        crate::state::ComponentArrayOp::Insert,
    )
    .unwrap();
}

#[test]
fn a_stale_settings_list_edit_cannot_overwrite_an_external_change() {
    let (_temp, mut state, path) = state_with_bus_settings();
    insert_bus(&mut state);
    let revision = project_settings_revision(&state, "audio_buses").unwrap();

    let external = format!(
        "{}\n# tuned by hand\n",
        std::fs::read_to_string(&path).unwrap()
    );
    std::fs::write(&path, &external).unwrap();

    for edit in [
        DataFieldEdit::Array {
            path: "buses",
            op: crate::state::ComponentArrayOp::Insert,
        },
        DataFieldEdit::Array {
            path: "buses",
            op: crate::state::ComponentArrayOp::Remove(0),
        },
        DataFieldEdit::Set {
            path: "buses[0].name",
            value: "Stale",
        },
    ] {
        let error = edit_project_settings_journaled(
            &mut state,
            "audio_buses",
            Some(&revision),
            "Stale edit",
            &[edit],
        )
        .unwrap_err();
        assert!(
            matches!(error, EditorProjectError::ExternalAssetChange(_)),
            "{error}"
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), external);
    }

    // The revision read after the change takes the same edit, and keeps it.
    let current = project_settings_revision(&state, "audio_buses").unwrap();
    assert_ne!(current, revision);
    edit_project_settings_journaled(
        &mut state,
        "audio_buses",
        Some(&current),
        "Add a bus",
        &[DataFieldEdit::Array {
            path: "buses",
            op: crate::state::ComponentArrayOp::Insert,
        }],
    )
    .unwrap();
    assert_eq!(bus_settings(&path)["buses"].as_array().unwrap().len(), 2);
    assert!(std::fs::read_to_string(&path)
        .unwrap()
        .contains("# tuned by hand"));
}

#[test]
fn a_settings_file_not_yet_written_has_a_revision_a_new_file_outdates() {
    let (_temp, mut state, path) = state_with_bus_settings();
    assert!(!path.exists());
    let absent = project_settings_revision(&state, "audio_buses").unwrap();

    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "master_db = 3.0\n").unwrap();
    let error = edit_project_settings_journaled(
        &mut state,
        "audio_buses",
        Some(&absent),
        "Stale edit",
        &[DataFieldEdit::Array {
            path: "buses",
            op: crate::state::ComponentArrayOp::Insert,
        }],
    )
    .unwrap_err();
    assert!(
        matches!(error, EditorProjectError::ExternalAssetChange(_)),
        "{error}"
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "master_db = 3.0\n");

    std::fs::remove_file(&path).unwrap();
    let op = edit_project_settings_journaled(
        &mut state,
        "audio_buses",
        Some(&absent),
        "Add a bus",
        &[DataFieldEdit::Array {
            path: "buses",
            op: crate::state::ComponentArrayOp::Insert,
        }],
    )
    .unwrap();
    assert!(op.created);
    op.undo().unwrap();
    assert!(!path.exists());
    op.redo().unwrap();
    assert_eq!(bus_settings(&path)["buses"].as_array().unwrap().len(), 1);
}

#[test]
fn a_batch_of_settings_edits_is_one_undo_step_that_restores_the_source() {
    let (_temp, mut state, path) = state_with_bus_settings();
    insert_bus(&mut state);
    let revision = project_settings_revision(&state, "audio_buses").unwrap();
    let before = std::fs::read(&path).unwrap();

    let op = edit_project_settings_journaled(
        &mut state,
        "audio_buses",
        Some(&revision),
        "Add the music bus",
        &[
            DataFieldEdit::Array {
                path: "buses",
                op: crate::state::ComponentArrayOp::Insert,
            },
            DataFieldEdit::Set {
                path: "buses[1].name",
                value: "Music",
            },
            DataFieldEdit::Set {
                path: "buses[1].volume_db",
                value: "40",
            },
            DataFieldEdit::Set {
                path: "master_db",
                value: "-3",
            },
        ],
    )
    .unwrap();
    assert_eq!(op.label, "Add the music bus");
    assert_eq!(state.next_undo_transaction_ids(), [op.transaction_id]);
    assert_eq!(state.next_undo_label(), Some("Add the music bus"));
    assert_eq!(bus(&path, 1)["name"].as_str(), Some("Music"));
    assert_eq!(bus(&path, 1)["volume_db"].as_float(), Some(12.0));
    assert_eq!(bus_settings(&path)["master_db"].as_float(), Some(-3.0));
    let after = std::fs::read(&path).unwrap();

    op.undo().unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), before);
    op.redo().unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), after);
    op.undo().unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), before);

    // The source is back at the revision the batch read.
    assert_eq!(
        project_settings_revision(&state, "audio_buses").unwrap(),
        revision
    );
}

#[test]
fn undoing_a_settings_edit_leaves_an_external_change_alone() {
    let (_temp, mut state, path) = state_with_bus_settings();
    insert_bus(&mut state);
    let revision = project_settings_revision(&state, "audio_buses").unwrap();
    let op = edit_project_settings_journaled(
        &mut state,
        "audio_buses",
        Some(&revision),
        "Add a bus",
        &[DataFieldEdit::Array {
            path: "buses",
            op: crate::state::ComponentArrayOp::Insert,
        }],
    )
    .unwrap();

    let external = format!(
        "{}\n# tuned by hand\n",
        std::fs::read_to_string(&path).unwrap()
    );
    std::fs::write(&path, &external).unwrap();

    assert!(op.undo().is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), external);
    assert!(op.redo().is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), external);
}

#[test]
fn a_failing_settings_batch_writes_and_records_nothing() {
    let (_temp, mut state, path) = state_with_bus_settings();
    insert_bus(&mut state);
    let before = std::fs::read(&path).unwrap();
    let history = state.next_undo_transaction_ids();

    for (edits, schema_refused) in [
        // Refused by the schema before anything is applied.
        (
            vec![
                DataFieldEdit::Set {
                    path: "master_db",
                    value: "-3",
                },
                DataFieldEdit::Set {
                    path: "buses[0].pitch",
                    value: "1",
                },
            ],
            true,
        ),
        // Refused by the document: the second edit names no element.
        (
            vec![
                DataFieldEdit::Set {
                    path: "master_db",
                    value: "-3",
                },
                DataFieldEdit::Set {
                    path: "buses[9].name",
                    value: "Lost",
                },
            ],
            false,
        ),
    ] {
        let error = edit_project_settings_journaled(
            &mut state,
            "audio_buses",
            None,
            "Broken batch",
            &edits,
        )
        .unwrap_err();
        assert_eq!(
            matches!(error, EditorProjectError::UnknownSettingsField { .. }),
            schema_refused,
            "{error}"
        );
        assert_eq!(std::fs::read(&path).unwrap(), before);
        assert_eq!(state.next_undo_transaction_ids(), history);
    }

    let error = edit_project_settings_journaled(&mut state, "audio_buses", None, "Nothing", &[])
        .unwrap_err();
    assert!(
        matches!(error, EditorProjectError::InvalidSettingsFieldValue { .. }),
        "{error}"
    );
    assert_eq!(std::fs::read(&path).unwrap(), before);
}

#[test]
fn a_settings_batch_refuses_fields_that_rewrite_other_state() {
    let (_temp, mut state, _path) = state_with_bus_settings();
    let classification = |key: &str, field_key: &str| {
        SettingsCategory::new(
            key,
            key,
            SettingsSchema {
                sections: vec![SettingsSection {
                    title: key.to_string(),
                    fields: vec![field(field_key, SettingsFieldType::String, None)],
                }],
            },
        )
    };
    state.set_settings_categories(vec![
        classification("tags", "tags"),
        classification("collision", "presets"),
    ]);

    for (category, path) in [("tags", "tags[0]"), ("collision", "presets[0].mask")] {
        let error = edit_project_settings_journaled(
            &mut state,
            category,
            None,
            "Rewrite",
            &[DataFieldEdit::Set { path, value: "x" }],
        )
        .unwrap_err();
        assert!(
            matches!(
                &error,
                EditorProjectError::InvalidSettingsFieldValue { message, .. }
                    if message.contains("edited alone")
            ),
            "{error}"
        );
    }
}
