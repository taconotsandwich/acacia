use super::*;
use crate::presentation::{
    asset_structure::AssetStructurePanel,
    inspector::{InspectorPanel, InspectorRow},
};
use crate::state::ComponentArrayOp;

const MANIFEST: &str = r#"{
    "schemaVersion": 1,
    "types": [{
        "fullName": "Game.Scripts.WaveData",
        "name": "WaveData",
        "typeId": 9218765432101234567,
        "fields": [{
            "name": "waves",
            "tomlKey": "waves",
            "type": {
                "kind": "array",
                "element": {
                    "kind": "table",
                    "fields": [{
                        "name": "delay",
                        "displayName": "Delay",
                        "ty": { "kind": "f32" },
                        "visibility": {
                            "serializable": true,
                            "editorVisible": true,
                            "scriptVisible": true
                        }
                    }]
                }
            }
        }]
    }]
}"#;

/// A session on a project holding the data asset `waves`, selected in the
/// Inspector, and the asset's source file.
fn session_with_waves() -> (tempfile::TempDir, EditorSession, std::path::PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("waves");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let scripts = project_dir.join("builds/editor/debug/scripts-native");
    std::fs::create_dir_all(&scripts).unwrap();
    std::fs::write(
        scripts.join(crate::data_fields::DATA_MANIFEST_FILE),
        MANIFEST,
    )
    .unwrap();
    let source = project_dir.join("assets/waves.acaciadata");
    std::fs::write(
        &source,
        "type = \"WaveData\"\n\n[[waves]]\ndelay = 1.0\n\n[[waves]]\ndelay = 4.0\n",
    )
    .unwrap();
    assert!(
        session
            .register_asset("assets/waves.acaciadata")
            .is_success()
    );
    let id = session
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/waves.acaciadata")
        .unwrap()
        .id
        .clone();
    assert!(session.select_asset(&id).is_success());
    (temp, session, source)
}

fn row(session: &EditorSession, field_key: &str) -> InspectorRow {
    let snapshot = session.snapshot();
    InspectorPanel::from_snapshot(&snapshot, &AssetStructurePanel::from_snapshot(&snapshot))
        .rows
        .into_iter()
        .find(|row| row.field_key == field_key)
        .unwrap_or_else(|| panic!("no inspector row edits {field_key}"))
}

fn delays(source: &std::path::Path) -> Vec<f64> {
    let table: acacia_binary::Table =
        toml::from_str(&std::fs::read_to_string(source).unwrap()).unwrap();
    table["waves"]
        .as_array()
        .unwrap()
        .iter()
        .map(|wave| wave.as_table().unwrap()["delay"].as_float().unwrap())
        .collect()
}

#[test]
fn a_data_array_of_tables_edits_through_its_inspector_rows() {
    let (_temp, mut session, source) = session_with_waves();
    let header = row(&session, "waves");
    assert_eq!(header.editor_kind, "array-header");
    assert_eq!(header.value, "2");
    let element = row(&session, "waves[1]");
    assert_eq!(element.array_index, 1);
    let delay = row(&session, "waves[1].delay");
    assert_eq!(delay.value, "4.000");
    assert_eq!(delay.hints.foldout, ["waves [1]"]);

    assert!(
        session
            .edit_inspector_field(&delay.stamp, InspectorFieldEdit::Value("2.5"))
            .is_success()
    );
    assert_eq!(delays(&source), [1.0, 2.5]);

    let header = row(&session, "waves");
    assert!(
        session
            .edit_inspector_field(
                &header.stamp,
                InspectorFieldEdit::Array(ComponentArrayOp::Insert)
            )
            .is_success()
    );
    assert_eq!(delays(&source), [1.0, 2.5, 0.0]);

    let first = row(&session, "waves[0]");
    let moved = session.edit_inspector_field(
        &first.stamp,
        InspectorFieldEdit::Array(ComponentArrayOp::Move { from: 0, to: 2 }),
    );
    assert!(moved.is_success(), "{}", moved.message);
    assert_eq!(delays(&source), [2.5, 0.0, 1.0]);

    let last = row(&session, "waves[2]");
    assert!(
        session
            .edit_inspector_field(
                &last.stamp,
                InspectorFieldEdit::Array(ComponentArrayOp::Remove(2))
            )
            .is_success()
    );
    assert_eq!(delays(&source), [2.5, 0.0]);

    assert!(session.undo().is_success());
    assert_eq!(delays(&source), [2.5, 0.0, 1.0]);
}

/// Settings categories holding a list of bus records.
fn bus_categories() -> Vec<crate::settings_fields::SettingsCategory> {
    use acacia_app::{SettingsFieldDef, SettingsFieldType, SettingsSchema, SettingsSection};
    let field = |key: &str, field_type| SettingsFieldDef {
        key: key.to_string(),
        label: key.to_string(),
        field_type,
        tooltip: None,
        range: None,
        variants: None,
    };
    let bus = field(
        "bus",
        SettingsFieldType::Record {
            fields: vec![field("name", SettingsFieldType::String)],
        },
    );
    vec![crate::settings_fields::SettingsCategory::new(
        "audio_buses",
        "Audio Buses",
        SettingsSchema {
            sections: vec![SettingsSection {
                title: "Mixer".to_string(),
                fields: vec![field(
                    "buses",
                    SettingsFieldType::List {
                        element: Box::new(bus),
                    },
                )],
            }],
        },
    )]
}

#[test]
fn a_settings_list_of_records_edits_through_its_inspector_rows() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("buses");
    let (session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let mut session = session.with_settings_categories(bus_categories());
    assert!(session.select_project_settings().is_success());
    let path = project_dir.join("settings/project/audio_buses.acaciadata");
    let names = || -> Vec<String> {
        let table: acacia_binary::Table =
            toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        table["buses"]
            .as_array()
            .unwrap()
            .iter()
            .map(|bus| {
                bus.as_table().unwrap()["name"]
                    .as_str()
                    .unwrap()
                    .to_string()
            })
            .collect()
    };

    let header = row(&session, "audio_buses/buses");
    assert_eq!(header.editor_kind, "array-header");
    assert_eq!(header.value, "0");
    for _ in 0..2 {
        let header = row(&session, "audio_buses/buses");
        assert!(
            session
                .edit_inspector_field(
                    &header.stamp,
                    InspectorFieldEdit::Array(ComponentArrayOp::Insert)
                )
                .is_success()
        );
    }
    for (index, name) in ["Music", "Effects"].into_iter().enumerate() {
        let name_row = row(&session, &format!("audio_buses/buses[{index}].name"));
        assert_eq!(name_row.hints.foldout, [format!("buses [{index}]")]);
        assert!(
            session
                .edit_inspector_field(&name_row.stamp, InspectorFieldEdit::Value(name))
                .is_success()
        );
    }
    assert_eq!(names(), ["Music", "Effects"]);

    let second = row(&session, "audio_buses/buses[1]");
    assert_eq!(second.array_index, 1);
    assert!(
        session
            .edit_inspector_field(
                &second.stamp,
                InspectorFieldEdit::Array(ComponentArrayOp::Move { from: 1, to: 0 }),
            )
            .is_success()
    );
    assert_eq!(names(), ["Effects", "Music"]);
    assert!(session.undo().is_success());
    assert_eq!(names(), ["Music", "Effects"]);
}

/// A data type whose header a typed importer imports: the material shader
/// importer resolves its `shader` reference and refuses it by field.
const SHADER_MANIFEST: &str = r#"{
    "schemaVersion": 1,
    "types": [{
        "fullName": "acacia.material.materialshader",
        "name": "acacia.material.materialshader",
        "typeId": 1234567890123456789,
        "fields": [
            { "name": "shader", "tomlKey": "shader", "type": { "kind": "string" } }
        ]
    }]
}"#;

#[test]
fn an_edit_that_stops_importing_marks_its_row_until_it_imports_again() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("shaders");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let scripts = project_dir.join("builds/editor/debug/scripts-native");
    std::fs::create_dir_all(&scripts).unwrap();
    std::fs::write(
        scripts.join(crate::data_fields::DATA_MANIFEST_FILE),
        SHADER_MANIFEST,
    )
    .unwrap();
    std::fs::write(
        project_dir.join("assets/target.acaciadata"),
        "type = \"Placeholder\"\n",
    )
    .unwrap();
    assert!(
        session
            .register_asset("assets/target.acaciadata")
            .is_success()
    );
    std::fs::write(
        project_dir.join("assets/look.acaciadata"),
        "type = \"acacia.material.materialshader\"\nschema = 1\n\
         shader = \"project://assets/target.acaciadata\"\n",
    )
    .unwrap();
    assert!(
        session
            .register_asset("assets/look.acaciadata")
            .is_success()
    );
    let id = session
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/look.acaciadata")
        .unwrap()
        .id
        .clone();
    assert!(session.select_asset(&id).is_success());
    assert_eq!(row(&session, "shader").diagnostic, "");

    let shader = row(&session, "shader");
    assert!(
        session
            .edit_inspector_field(
                &shader.stamp,
                InspectorFieldEdit::Value("project://assets/missing.acaciadata"),
            )
            .is_success()
    );
    let refused = row(&session, "shader");
    assert!(
        refused.diagnostic.contains("names no asset"),
        "{}",
        refused.diagnostic
    );
    assert!(
        session
            .snapshot()
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.asset_field() == Some("shader"))
    );

    assert!(
        session
            .edit_inspector_field(
                &refused.stamp,
                InspectorFieldEdit::Value("project://assets/target.acaciadata"),
            )
            .is_success()
    );
    assert_eq!(row(&session, "shader").diagnostic, "");
    assert!(session.snapshot().diagnostics.is_empty());
}
