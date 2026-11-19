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
