use super::*;
use acacia_editor_protocol::EditorHostValue;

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
                        "name": "enemy",
                        "displayName": "Enemy",
                        "ty": { "kind": "string" },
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

fn edit(fields: &[(&str, EditorHostValue)]) -> EditorHostValue {
    EditorHostValue::Object(
        fields
            .iter()
            .map(|(name, value)| ((*name).to_string(), value.clone()))
            .collect(),
    )
}

fn edit_fields(
    host: &mut EditorFixture,
    id: &str,
    revision: Option<&str>,
    edits: Vec<EditorHostValue>,
) -> EditorHostResponse {
    let mut request = EditorHostRequest::new("Acacia.Editor.Assets.EditorAssets.EditFields")
        .with_argument("id", id.into())
        .with_argument("undoLabel", "Add a wave".into())
        .with_argument("edits", EditorHostValue::List(edits));
    if let Some(revision) = revision {
        request = request.with_argument("revision", revision.into());
    }
    host.dispatch(request)
}

fn enemies(file: &std::path::Path) -> Vec<String> {
    let table: acacia_binary::Table =
        toml::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    table["waves"]
        .as_array()
        .unwrap()
        .iter()
        .map(|wave| {
            wave.as_table().unwrap()["enemy"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect()
}

#[test]
fn an_extension_edits_data_fields_as_one_step_against_the_revision_it_read() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let scripts = project_dir.join("builds/editor/debug/scripts-native");
    std::fs::create_dir_all(&scripts).unwrap();
    std::fs::write(
        scripts.join(crate::data_fields::DATA_MANIFEST_FILE),
        MANIFEST,
    )
    .unwrap();
    let mut host = EditorFixture::with_session(session);
    let path = "assets/waves.acaciadata";
    let file = project_dir.join(path);
    let written = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Assets.EditorAssets.WriteBytes")
            .with_argument("path", path.into())
            .with_argument(
                "bytes",
                base64::Engine::encode(
                    &base64::engine::general_purpose::STANDARD,
                    "type = \"WaveData\"\n\n[[waves]]\nenemy = \"slime\"\n",
                )
                .into(),
            )
            .with_argument("undoLabel", "Create waves".into()),
    );
    assert!(written.is_success(), "{written:?}");
    let id = written.value.unwrap().as_str().unwrap().to_string();
    let revision = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Assets.EditorAssets.GetSourceRevision")
            .with_argument("id", id.as_str().into()),
    );
    assert!(revision.is_success(), "{revision:?}");
    let revision = revision.value.unwrap().as_str().unwrap().to_string();

    let added = edit_fields(
        &mut host,
        &id,
        Some(&revision),
        vec![
            edit(&[("path", "waves".into()), ("op", "add".into())]),
            edit(&[("path", "waves[1].enemy".into()), ("value", "bat".into())]),
            edit(&[
                ("path", "waves".into()),
                ("op", "move".into()),
                ("index", EditorHostValue::U64(1)),
                ("to", EditorHostValue::U64(0)),
            ]),
        ],
    );
    assert!(added.is_success(), "{added:?}");
    assert_eq!(enemies(&file), ["bat", "slime"]);
    let label = host.dispatch(EditorHostRequest::new(
        "Acacia.Editor.Undo.EditorUndo.NextUndoLabel",
    ));
    assert_eq!(label.value.unwrap().as_str(), Some("Add a wave"));

    let stale = edit_fields(
        &mut host,
        &id,
        Some(&revision),
        vec![edit(&[
            ("path", "waves[0].enemy".into()),
            ("value", "ghost".into()),
        ])],
    );
    assert!(!stale.is_success(), "{stale:?}");
    let malformed = edit_fields(
        &mut host,
        &id,
        None,
        vec![edit(&[("path", "waves".into()), ("op", "remove".into())])],
    );
    assert!(!malformed.is_success(), "{malformed:?}");
    assert_eq!(enemies(&file), ["bat", "slime"]);

    let undone = host.dispatch(EditorHostRequest::new("Acacia.Editor.Undo.EditorUndo.Undo"));
    assert!(undone.is_success(), "{undone:?}");
    assert_eq!(enemies(&file), ["slime"]);
}
