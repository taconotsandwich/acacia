//! The presentation helpers of a CoreClr window and a Rust window do the same
//! thing to the same document: both windows run the same writes in response to
//! the same clicks, and the same assertions read the mounted document back.

use super::window_fixture::{Backend, WindowEditor, WindowPlugin, open_plugin_window};
use super::*;
use acacia_ui_api::{UIBindingId, UICollectionFieldId, UICollectionId};
use acacia_ui_mount::{
    UIBindingValue, UISelectionKey, presentation_binding, presentation_checked, presentation_collection,
    presentation_enabled, presentation_hidden, presentation_number, presentation_state, presentation_text,
};

const PLUGIN: WindowPlugin<'static> = WindowPlugin {
    window: "fixture.presentation-probe",
    document_path: "assets/editor/Probe.html",
    document: include_str!("presentation_helpers/Probe.html"),
    managed_source: include_str!("presentation_helpers/probe_window.cs"),
    rust_source: include_str!("presentation_helpers/probe_window.rs"),
    rust_dependencies: &[],
};

#[test]
fn managed_window_presentation_helpers_change_the_mounted_document() {
    presentation_helpers(Backend::CoreClr);
}

#[test]
fn rust_window_presentation_helpers_change_the_mounted_document() {
    presentation_helpers(Backend::Rust);
}

fn rows(editor: &WindowEditor) -> Vec<(UISelectionKey, String)> {
    let label = UICollectionFieldId::from_name("label");
    editor
        .read(|_, document| presentation_collection(document, UICollectionId::from_name("rows")))
        .unwrap()
        .into_iter()
        .map(|record| {
            let text = record
                .fields
                .iter()
                .find_map(|(field, value)| (*field == label).then(|| value.as_text()).flatten().map(str::to_owned))
                .unwrap();
            (record.key, text)
        })
        .collect()
}

fn integer(key: i64, label: &str) -> (UISelectionKey, String) {
    (UISelectionKey::Integer(key), label.into())
}

fn text(key: &str, label: &str) -> (UISelectionKey, String) {
    (UISelectionKey::Text(key.into()), label.into())
}

fn presentation_helpers(backend: Backend) {
    let _turn = managed_session_turn();
    let mut editor = open_plugin_window(backend, &PLUGIN, "probe-apply");
    let note = editor.element("probe-note");
    let title = editor.element("probe-title");
    let detail = editor.element("probe-detail");
    let gain = editor.element("probe-gain");
    let mute = editor.element("probe-mute");

    // What the author wrote, before any helper ran.
    let authored = editor.rect("probe-note");
    assert_eq!((authored.width.get(), authored.height.get()), (180.0, 24.0));
    assert_eq!(
        editor
            .read(|world, document| presentation_text(world, document, title))
            .as_deref(),
        Ok("authored title")
    );
    assert_eq!(rows(&editor), []);
    assert!(
        editor
            .read(|world, document| presentation_enabled(world, document, mute))
            .unwrap()
    );

    editor.click("probe-apply");
    let status = editor.element("probe-status");
    assert_eq!(
        editor
            .read(|world, document| presentation_text(world, document, status))
            .as_deref(),
        Ok("applied"),
        "every helper answered that it took the write"
    );
    let styled = editor.rect("probe-note");
    assert_eq!(
        styled.width.get(),
        137.0,
        "the style binding updates the bound custom property"
    );
    assert_eq!(styled.height.get(), 48.0, "the class write matches the authored rule");
    assert_eq!(
        editor.read(|world, document| presentation_state(world, document, note, "armed")),
        Ok(true)
    );
    assert_eq!(
        editor
            .read(|world, document| presentation_text(world, document, title))
            .as_deref(),
        Ok("managed title")
    );
    assert_eq!(
        editor.read(|_, document| presentation_binding(document, UIBindingId::from_name("caption"))),
        Ok(Some(UIBindingValue::text("managed title".into())))
    );
    assert_eq!(
        editor
            .read(|world, document| presentation_text(world, document, detail))
            .as_deref(),
        Ok("managed detail")
    );
    assert_eq!(
        rows(&editor),
        [
            integer(3, "row 3"),
            text("inserted", "row inserted"),
            integer(2, "row 2 updated"),
        ],
        "the diff applied after the replacement, in order"
    );
    assert_eq!(
        editor.read(|world, document| presentation_number(world, document, gain)),
        Ok(0.25)
    );
    assert_eq!(
        editor.read(|world, document| presentation_checked(world, document, mute)),
        Ok(true)
    );
    assert_eq!(
        editor.read(|world, document| presentation_enabled(world, document, mute)),
        Ok(false)
    );
    assert_eq!(
        editor.read(|world, document| presentation_hidden(world, document, gain)),
        Ok(false)
    );

    editor.click("probe-restore");
    let restored = editor.rect("probe-note");
    assert_eq!(
        (restored.width.get(), restored.height.get()),
        (180.0, 24.0),
        "clearing the style and the class gives the authored box back"
    );
    assert_eq!(
        editor.read(|world, document| presentation_state(world, document, note, "armed")),
        Ok(false)
    );
    assert_eq!(
        editor.read(|world, document| presentation_hidden(world, document, gain)),
        Ok(true)
    );
    assert_eq!(rows(&editor), [], "Clear empties the collection");

    editor.click("probe-refused");
    assert_eq!(
        editor
            .read(|world, document| presentation_text(world, document, status))
            .as_deref(),
        Ok("refused"),
        "a binding value of the wrong kind is refused at the call"
    );
    assert_eq!(
        editor.rect("probe-note").width.get(),
        180.0,
        "a binding value of the wrong kind leaves the property alone"
    );
    assert_eq!(
        rows(&editor),
        [integer(1, "kept")],
        "a diff naming an unknown key leaves the whole collection alone"
    );

    editor.stop();
}
