use acacia_editor_rs::{
    EditorGui, EditorWindow, UIPresentation, editor_window,
    ui::{
        UiEventId, UiEventPhase,
        presentation::{UiBindingWrite, UiCollectionChange, UiCollectionField, UiCollectionKey, UiCollectionRecord},
    },
};

const ROWS: &str = "rows";

fn label(value: &str) -> UiCollectionField {
    UiCollectionField::new("label", value)
}

fn row(key: impl Into<UiCollectionKey>, value: &str) -> UiCollectionRecord {
    UiCollectionRecord::new(key, vec![label(value)])
}

fn element(
    ui: &UIPresentation,
    id: &str,
) -> Result<acacia_editor_rs::ui::UiElementId, Box<dyn std::error::Error + Send + Sync>> {
    Ok(ui.find_element(id)?.ok_or_else(|| format!("Missing {id}"))?)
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
            if action.event.what() != (UiEventId::Click, UiEventPhase::End) {
                return Ok(());
            }
            let ui = gui.presentation()?.ok_or("The editor UI canvas is not mounted")?;
            let note = element(&ui, "probe-note")?;
            let gain = element(&ui, "probe-gain")?;
            let mute = element(&ui, "probe-mute")?;
            let status = element(&ui, "probe-status")?;
            let mut took = ui.set_binding("note-width", 137.0)?;
            took &= ui.set_class(note, "tall", true)?;
            took &= ui.set_state(note, ui.resolve_state("armed")?, true)?;
            took &= ui.set_binding("caption", "managed title")?;
            took &= ui.apply_bindings(&[UiBindingWrite::new("detail", "managed detail")])?;
            took &= ui.replace_collection(
                ROWS,
                &[
                    row(1_i64, "row 1"),
                    row(2_i64, "row 2"),
                    row(3_i64, "row 3"),
                ],
            )?;
            took &= ui.apply_collection_diff(
                ROWS,
                &[
                    UiCollectionChange::Insert {
                        record: row("inserted", "row inserted"),
                        after: Some(1_i64.into()),
                    },
                    UiCollectionChange::Update {
                        key: 2_i64.into(),
                        fields: vec![label("row 2 updated")],
                    },
                    UiCollectionChange::Move {
                        key: 3_i64.into(),
                        after: None,
                    },
                    UiCollectionChange::Remove(1_i64.into()),
                ],
            )?;
            took &= ui.set_number(gain, 0.25)?;
            took &= ui.set_checked(mute, true)?;
            took &= ui.set_enabled(mute, false)?;
            if took {
                ui.set_text(status, "applied")?;
            }
            Ok(())
        })?;
        gui.on_action("probe-restore", |_, gui, action| {
            if action.event.what() != (UiEventId::Click, UiEventPhase::End) {
                return Ok(());
            }
            let ui = gui.presentation()?.ok_or("The editor UI canvas is not mounted")?;
            let note = element(&ui, "probe-note")?;
            let gain = element(&ui, "probe-gain")?;
            ui.set_binding("note-width", 180.0)?;
            ui.set_class(note, "tall", false)?;
            ui.set_state(note, ui.resolve_state("armed")?, false)?;
            ui.set_visible(gain, false)?;
            ui.apply_collection_diff(ROWS, &[UiCollectionChange::Clear])?;
            Ok(())
        })?;
        gui.on_action("probe-refused", |_, gui, action| {
            if action.event.what() != (UiEventId::Click, UiEventPhase::End) {
                return Ok(());
            }
            let ui = gui.presentation()?.ok_or("The editor UI canvas is not mounted")?;
            ui.set_binding("note-width", "not-a-number")?;
            ui.replace_collection(ROWS, &[row(1_i64, "kept")])?;
            ui.apply_collection_diff(
                ROWS,
                &[
                    UiCollectionChange::Update {
                        key: 1_i64.into(),
                        fields: vec![label("lost")],
                    },
                    UiCollectionChange::Remove(99_i64.into()),
                ],
            )?;
            Ok(())
        })?;
        Ok(())
    }
}
