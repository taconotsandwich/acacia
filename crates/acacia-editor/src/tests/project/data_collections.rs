// Nested fields and collections of `.acaciadata` typed data, edited by path.

/// A data type with an array of tables and an array of strings.
const WAVE_MANIFEST_FIXTURE: &str = r#"{
    "schemaVersion": 1,
    "types": [
        {
            "fullName": "Game.Scripts.WaveData",
            "name": "WaveData",
            "typeId": 9218765432101234567,
            "fields": [
                {
                    "name": "waves",
                    "tomlKey": "waves",
                    "type": {
                        "kind": "array",
                        "element": {
                            "kind": "table",
                            "fields": [
                                {
                                    "name": "delay",
                                    "displayName": "Delay",
                                    "ty": { "kind": "f32" },
                                    "visibility": {
                                        "serializable": true,
                                        "editorVisible": true,
                                        "scriptVisible": true
                                    }
                                },
                                {
                                    "name": "enemy",
                                    "displayName": "Enemy",
                                    "ty": { "kind": "string" },
                                    "visibility": {
                                        "serializable": true,
                                        "editorVisible": true,
                                        "scriptVisible": true
                                    }
                                }
                            ]
                        }
                    }
                },
                {
                    "name": "tags",
                    "tomlKey": "tags",
                    "type": { "kind": "array", "element": { "kind": "string" } }
                }
            ]
        }
    ]
}"#;

const WAVES: &str = "type = \"WaveData\"\n\
                     tags = [\"a\", \"b\", \"c\"]\n\
                     \n\
                     # The opening wave.\n\
                     [[waves]]\n\
                     delay = 1.0\n\
                     enemy = \"slime\"\n\
                     \n\
                     [[waves]]\n\
                     delay = 4.0 # long pause\n\
                     enemy = \"bat\"\n";

fn wave_value(source: &Path, path: &str) -> acacia_binary::Value {
    let text = std::fs::read_to_string(source).unwrap();
    let table: acacia_binary::Table = toml::from_str(&text).unwrap();
    let segments = crate::state::parse_field_path(path).unwrap();
    let mut value = acacia_binary::Value::Table(table);
    for segment in segments {
        value = match segment {
            crate::state::FieldPathSeg::Key(key) => value.as_table().unwrap()[&key].clone(),
            crate::state::FieldPathSeg::Index(index) => value.as_array().unwrap()[index].clone(),
        };
    }
    value
}

#[test]
fn a_nested_data_field_edits_in_place_and_undoes_exactly() {
    let (_temp, mut state, service, asset_id, source) = project_with_data_asset(
        Some(WAVE_MANIFEST_FIXTURE),
        "assets/data/waves.acaciadata",
        WAVES,
    );
    let before = std::fs::read(&source).unwrap();

    let op = set_project_asset_field_journaled(
        &service,
        &mut state,
        &asset_id,
        "waves[1].delay",
        "2.5",
    )
    .unwrap();

    let after = std::fs::read_to_string(&source).unwrap();
    assert_eq!(wave_value(&source, "waves[1].delay").as_float(), Some(2.5));
    assert_eq!(wave_value(&source, "waves[0].delay").as_float(), Some(1.0));
    assert!(after.contains("# The opening wave."), "{after}");
    assert!(after.contains("# long pause"), "{after}");
    op.undo(&service).unwrap();
    assert_eq!(std::fs::read(&source).unwrap(), before);
}

#[test]
fn data_arrays_take_appended_removed_and_moved_elements() {
    let (_temp, mut state, service, asset_id, source) = project_with_data_asset(
        Some(WAVE_MANIFEST_FIXTURE),
        "assets/data/waves.acaciadata",
        WAVES,
    );

    edit_project_data_array_journaled(
        &service,
        &mut state,
        &asset_id,
        "waves",
        crate::state::ComponentArrayOp::Insert,
    )
    .unwrap();
    assert_eq!(wave_value(&source, "waves").as_array().unwrap().len(), 3);
    assert_eq!(wave_value(&source, "waves[2].delay").as_float(), Some(0.0));
    assert_eq!(wave_value(&source, "waves[2].enemy").as_str(), Some(""));

    edit_project_data_array_journaled(
        &service,
        &mut state,
        &asset_id,
        "tags",
        crate::state::ComponentArrayOp::Move { from: 0, to: 2 },
    )
    .unwrap();
    edit_project_data_array_journaled(
        &service,
        &mut state,
        &asset_id,
        "tags",
        crate::state::ComponentArrayOp::Remove(0),
    )
    .unwrap();
    assert_eq!(
        wave_value(&source, "tags"),
        acacia_binary::Value::Array(vec!["c".into(), "a".into()])
    );

    let removed = edit_project_data_array_journaled(
        &service,
        &mut state,
        &asset_id,
        "waves",
        crate::state::ComponentArrayOp::Remove(0),
    )
    .unwrap();
    assert_eq!(wave_value(&source, "waves[0].enemy").as_str(), Some("bat"));
    removed.undo(&service).unwrap();
    assert_eq!(wave_value(&source, "waves[0].enemy").as_str(), Some("slime"));
}

#[test]
fn a_moved_table_of_a_data_array_takes_its_new_place() {
    let (_temp, mut state, service, asset_id, source) = project_with_data_asset(
        Some(WAVE_MANIFEST_FIXTURE),
        "assets/data/waves.acaciadata",
        WAVES,
    );

    edit_project_data_array_journaled(
        &service,
        &mut state,
        &asset_id,
        "waves",
        crate::state::ComponentArrayOp::Move { from: 0, to: 1 },
    )
    .unwrap();

    assert_eq!(wave_value(&source, "waves[0].enemy").as_str(), Some("bat"));
    assert_eq!(wave_value(&source, "waves[1].enemy").as_str(), Some("slime"));
}

#[test]
fn appending_to_an_unset_data_array_creates_it() {
    let (_temp, mut state, service, asset_id, source) = project_with_data_asset(
        Some(WAVE_MANIFEST_FIXTURE),
        "assets/data/waves.acaciadata",
        "type = \"WaveData\"\n",
    );

    edit_project_data_array_journaled(
        &service,
        &mut state,
        &asset_id,
        "tags",
        crate::state::ComponentArrayOp::Insert,
    )
    .unwrap();

    assert_eq!(
        wave_value(&source, "tags"),
        acacia_binary::Value::Array(vec!["".into()])
    );
}

#[test]
fn data_paths_outside_the_schema_or_the_document_are_refused() {
    let (_temp, mut state, service, asset_id, source) = project_with_data_asset(
        Some(WAVE_MANIFEST_FIXTURE),
        "assets/data/waves.acaciadata",
        WAVES,
    );
    let before = std::fs::read(&source).unwrap();

    let error =
        set_project_asset_field_journaled(&service, &mut state, &asset_id, "waves[0].speed", "1")
            .unwrap_err();
    assert!(
        matches!(error, EditorProjectError::UnknownDataField { .. }),
        "{error}"
    );
    let error =
        set_project_asset_field_journaled(&service, &mut state, &asset_id, "waves[5].delay", "1")
            .unwrap_err();
    assert!(
        matches!(error, EditorProjectError::InvalidDataFieldValue { .. }),
        "{error}"
    );
    let error = edit_project_data_array_journaled(
        &service,
        &mut state,
        &asset_id,
        "tags",
        crate::state::ComponentArrayOp::Remove(9),
    )
    .unwrap_err();
    assert!(
        matches!(error, EditorProjectError::InvalidDataFieldValue { .. }),
        "{error}"
    );
    let error = edit_project_data_array_journaled(
        &service,
        &mut state,
        &asset_id,
        "waves[0].delay",
        crate::state::ComponentArrayOp::Insert,
    )
    .unwrap_err();
    assert!(
        matches!(error, EditorProjectError::InvalidDataFieldValue { .. }),
        "{error}"
    );
    assert_eq!(std::fs::read(&source).unwrap(), before);
}
