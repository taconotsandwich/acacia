use acacia_editor_rs::{
    BindingWrite, CollectionChange, CollectionField, CollectionKey, CollectionRecord, EditorGui,
    EditorWindow, StyleValue, UiPresentation, editor_window,
    ui::{UiEventId, UiEventPhase},
};

const ROWS: &str = "rows";

fn width() -> acacia_editor_rs::ui::UiPropertyId {
    acacia_ui_style::longhand_id("width").expect("width is a longhand")
}

fn label(value: &str) -> CollectionField {
    CollectionField::new("label", value)
}

fn row(key: impl Into<CollectionKey>, value: &str) -> CollectionRecord {
    CollectionRecord::new(key, vec![label(value)])
}

fn element(ui: &UiPresentation, id: &str) -> Result<acacia_editor_rs::ui::UiElementId, String> {
    ui.find_element(id)?.ok_or_else(|| format!("Missing {id}"))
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
    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), String> {
        gui.load("assets/editor/Probe.html")?;
        gui.on_action("probe-apply", |_, gui, action| {
            if action.event.what() != (UiEventId::Click, UiEventPhase::End) {
                return Ok(());
            }
            let ui = gui.presentation()?;
            let note = element(&ui, "probe-note")?;
            let gain = element(&ui, "probe-gain")?;
            let mute = element(&ui, "probe-mute")?;
            let status = element(&ui, "probe-status")?;
            let mut took = ui.set(note, width(), &StyleValue::Pixels(137.0))?;
            took &= ui.set_class(note, "tall", true)?;
            took &= ui.set_state(note, ui.resolve_state("armed")?, true)?;
            took &= ui.set_binding("caption", "managed title")?;
            took &= ui.apply_bindings(&[BindingWrite::new("detail", "managed detail")])?;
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
                    CollectionChange::Insert {
                        record: row("inserted", "row inserted"),
                        after: Some(1_i64.into()),
                    },
                    CollectionChange::Update {
                        key: 2_i64.into(),
                        fields: vec![label("row 2 updated")],
                    },
                    CollectionChange::Move {
                        key: 3_i64.into(),
                        after: None,
                    },
                    CollectionChange::Remove(1_i64.into()),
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
            let ui = gui.presentation()?;
            let note = element(&ui, "probe-note")?;
            let gain = element(&ui, "probe-gain")?;
            ui.clear(note, width())?;
            ui.set_class(note, "tall", false)?;
            ui.set_state(note, ui.resolve_state("armed")?, false)?;
            ui.set_visible(gain, false)?;
            ui.apply_collection_diff(ROWS, &[CollectionChange::Clear])?;
            Ok(())
        })?;
        gui.on_action("probe-refused", |_, gui, action| {
            if action.event.what() != (UiEventId::Click, UiEventPhase::End) {
                return Ok(());
            }
            let ui = gui.presentation()?;
            let note = element(&ui, "probe-note")?;
            ui.set(note, width(), &StyleValue::Number(7.0))?;
            ui.replace_collection(ROWS, &[row(1_i64, "kept")])?;
            ui.apply_collection_diff(
                ROWS,
                &[
                    CollectionChange::Update {
                        key: 1_i64.into(),
                        fields: vec![label("lost")],
                    },
                    CollectionChange::Remove(99_i64.into()),
                ],
            )?;
            Ok(())
        })
    }
}
