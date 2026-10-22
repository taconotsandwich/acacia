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
