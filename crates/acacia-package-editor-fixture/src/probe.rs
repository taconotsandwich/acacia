//! The probe window of the editor app's presentation helper test: the
//! window its C# twin `probe_window.cs` declares, running the same writes
//! on the project's `Probe.html` in answer to the same clicks.

use acacia_editor_rs::{Document, EditorDomError, EditorGui, EditorWindow, Element, editor_window};
use acacia_ui_api::{
    UIBindingWrite, UICollectionChange, UICollectionField, UICollectionKey, UICollectionRecord, UICommandError,
};

const ROWS: &str = "rows";

fn label(value: &str) -> UICollectionField {
    UICollectionField::new("label", value)
}

fn row(key: impl Into<UICollectionKey>, value: &str) -> UICollectionRecord {
    UICollectionRecord::new(key, vec![label(value)])
}

fn element(doc: &Document, id: &str) -> Result<Element, Box<dyn std::error::Error + Send + Sync>> {
    Ok(doc.get_element_by_id(id)?.ok_or_else(|| format!("Missing {id}"))?)
}

#[derive(Default)]
struct PresentationProbe;

#[editor_window(
    id = "fixture.presentation-probe",
    title = "Probe",
    category = "Tools",
    dock = "Right",
    instances = "Multiple"
)]
impl EditorWindow for PresentationProbe {
    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        gui.load("assets/editor/Probe.html")?;
        gui.on_action("probe-apply", |_, gui, action| {
            if action.event_type() != "click" {
                return Ok(());
            }
            let doc = gui.document()?.ok_or("The editor UI canvas is not mounted")?;
            let note = element(&doc, "probe-note")?;
            let gain = element(&doc, "probe-gain")?;
            let mute = element(&doc, "probe-mute")?;
            let status = element(&doc, "probe-status")?;
            let mut took = doc.set_binding("note-width", 137.0)?;
            took &= note.class_list().add("tall")?;
            took &= note.set_state("armed", true)?;
            took &= doc.set_binding("caption", "managed title")?;
            took &= doc.apply_bindings(&[UIBindingWrite::new("detail", "managed detail")])?;
            took &= doc.replace_collection(ROWS, &[row(1_i64, "row 1"), row(2_i64, "row 2"), row(3_i64, "row 3")])?;
            took &= doc.apply_collection_diff(
                ROWS,
                &[
                    UICollectionChange::Insert {
                        record: row("inserted", "row inserted"),
                        after: Some(1_i64.into()),
                    },
                    UICollectionChange::Update {
                        key: 2_i64.into(),
                        fields: vec![label("row 2 updated")],
                    },
                    UICollectionChange::Move {
                        key: 3_i64.into(),
                        after: None,
                    },
                    UICollectionChange::Remove(1_i64.into()),
                ],
            )?;
            took &= gain.set_number(0.25)?;
            took &= mute.set_checked(true)?;
            took &= mute.set_enabled(false)?;
            if took {
                status.set_text_content("applied")?;
            }
            Ok(())
        })?;
        gui.on_action("probe-restore", |_, gui, action| {
            if action.event_type() != "click" {
                return Ok(());
            }
            let doc = gui.document()?.ok_or("The editor UI canvas is not mounted")?;
            let note = element(&doc, "probe-note")?;
            let gain = element(&doc, "probe-gain")?;
            doc.set_binding("note-width", 180.0)?;
            note.class_list().remove("tall")?;
            note.set_state("armed", false)?;
            gain.set_hidden(true)?;
            doc.apply_collection_diff(ROWS, &[UICollectionChange::Clear])?;
            Ok(())
        })?;
        gui.on_action("probe-refused", |_, gui, action| {
            if action.event_type() != "click" {
                return Ok(());
            }
            let doc = gui.document()?.ok_or("The editor UI canvas is not mounted")?;
            let status = element(&doc, "probe-status")?;
            if let Err(EditorDomError::UICommand(UICommandError::WrongValueKind)) =
                doc.set_binding("note-width", "not-a-number")
            {
                status.set_text_content("refused")?;
            }
            doc.replace_collection(ROWS, &[row(1_i64, "kept")])?;
            doc.apply_collection_diff(
                ROWS,
                &[
                    UICollectionChange::Update {
                        key: 1_i64.into(),
                        fields: vec![label("lost")],
                    },
                    UICollectionChange::Remove(99_i64.into()),
                ],
            )?;
            Ok(())
        })?;
        Ok(())
    }
}
