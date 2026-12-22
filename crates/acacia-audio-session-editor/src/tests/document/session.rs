use acacia_editor_protocol::routes::api;
use acacia_editor_rs::json;

use super::*;
use crate::tests::Editor;

const PATH: &str = "assets/audio/step.acaciadata";

/// The asset at [`PATH`] as a session read it, holding `saved`.
fn asset(saved: &str) -> DocumentSession {
    DocumentSession {
        source: DocumentSource::Asset {
            id: "step".into(),
            path: PATH.into(),
        },
        data_type: "acacia.audio.audioevent".into(),
        saved: saved.into(),
        draft: None,
        revision: "r1".into(),
        conflict: false,
        diagnostics: Vec::new(),
    }
}

#[test]
fn the_text_is_the_unsaved_edit_while_there_is_one() {
    let mut session = asset("name = \"step\"\n");
    assert_eq!(session.text(), "name = \"step\"\n");

    session.set_text("name = \"run\"\n".into());
    assert!(session.is_dirty());
    assert_eq!(session.text(), "name = \"run\"\n");

    session.set_text("name = \"step\"\n".into());
    assert!(!session.is_dirty());
    assert_eq!(session.text(), "name = \"step\"\n");
}

#[test]
fn staging_writes_only_what_the_edit_changed_and_leaves_it_unsaved() {
    let mut session = asset("# Shown in the mixer.\nname = \"step\"\npriority = 128\n");
    session
        .stage(|document: &mut toml::Table| {
            document.insert("priority".into(), toml::Value::Integer(64));
        })
        .unwrap();
    assert!(session.is_dirty());
    assert_eq!(
        session.text(),
        "# Shown in the mixer.\nname = \"step\"\npriority = 64\n"
    );

    let mut broken = asset("name = [");
    assert!(broken.stage(|_: &mut toml::Table| {}).is_err());
    assert!(!broken.is_dirty());
}

#[test]
fn an_asset_document_takes_no_field_edits() {
    let mut session = asset("name = \"step\"\n");
    let error = session
        .edit_fields("Rename", &[FieldEdit::set("name", "run")])
        .unwrap_err();
    assert!(matches!(error, DocumentError::AssetsRequireTextSave), "{error}");
    assert_eq!(error.to_string(), "Asset documents change through their text");
}

#[test]
fn a_new_document_is_written_under_its_name_and_a_bad_name_is_refused() {
    for name in ["", "../escape", "step.acaciadata"] {
        let error = create_asset(name, "", "Create").unwrap_err();
        assert!(
            matches!(&error, DocumentError::InvalidDocumentName { name: bad } if bad == name),
            "{name:?}: {error}"
        );
    }

    let editor = Editor::new(|route, arguments| match route {
        api::EDITOR_SESSION_ASSETS_WRITE_BYTES => {
            assert_eq!(arguments["path"], "assets/audio/Rain Loop.acaciadata");
            assert_eq!(arguments["undoLabel"], "Create Rain Loop");
            Ok(json!("rain-loop"))
        }
        _ => Err(format!("No route '{route}' in this editor")),
    });
    let created = editor.inside(|| create_asset("Rain Loop", "name = \"rain\"\n", "Create Rain Loop"));
    assert_eq!(
        created.unwrap(),
        ("rain-loop".to_owned(), "assets/audio/Rain Loop.acaciadata".to_owned())
    );
}
