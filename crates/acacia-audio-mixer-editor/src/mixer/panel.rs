//! The mixer panel: the declared buses, and the commands that change them.

use acacia_audio::{AudioEvent, SnapshotData};
use acacia_editor_rs::ui::presentation::UiActionEvent;
use acacia_editor_rs::ui::{UiEventId, UiEventPhase};

use acacia_audio_session_editor::audio_panel;
use acacia_audio_session_editor::catalog::{EVENT_DATA_TYPE, SNAPSHOT_DATA_TYPE};
use acacia_audio_session_editor::document::host;
use acacia_audio_session_editor::document::project_buses;
use acacia_audio_session_editor::document::{
    AudioPanel, Diagnostic, DocumentSession, FieldEdit, PanelError, PanelHost, UndoGroup, action_text,
};

use super::plans::{plan_add_bus, plan_remove_bus, plan_rename_bus, plan_set_volume};
use acacia_audio_session_editor::catalog::load_mixer;

/// The `type` of the mixer's settings file.
use acacia_audio_session_editor::catalog::MIXER_DATA_TYPE;

const BUSES: &str = "mixer-buses";
const BUS_NAME: &str = "mixer-bus-name";
const BUS_VOLUME: &str = "mixer-bus-volume";
const NEW_NAME: &str = "mixer-bus-new-name";
const ADD: &str = "mixer-add-bus";
const SET_VOLUME: &str = "mixer-set-volume";
const RENAME: &str = "mixer-rename-bus";
const REMOVE: &str = "mixer-remove-bus";

acacia_editor_rs::package_asset!("mixer/mixer.html");

audio_panel! {
    id: "acacia-audio.mixer.buses",
    title: "Buses",
    data_type: MIXER_DATA_TYPE,
    document: "package://acacia-audio/mixer/mixer.html",
    landmark: BUSES,
    order: 0,
    actions: &[BUS_NAME, BUS_VOLUME, NEW_NAME, ADD, SET_VOLUME, RENAME, REMOVE],
    make: || Box::<MixerPanel>::default(),
}

#[derive(Default)]
struct MixerPanel {
    bus: String,
    volume: String,
    new_name: String,
}

impl AudioPanel for MixerPanel {
    fn present(&mut self, host: &mut PanelHost<'_>) -> Result<(), PanelError> {
        let config = load_mixer(host.document.text())?;
        let buses = std::iter::once(format!("Master {} dB", config.master.volume_db))
            .chain(config.buses.iter().map(|bus| {
                let parent = bus
                    .parent
                    .as_deref()
                    .unwrap_or(acacia_audio_mixer::event::automation::MASTER_BUS);
                format!("{} {} dB -> {parent}", bus.name, bus.volume_db)
            }))
            .collect::<Vec<_>>()
            .join("\n");
        host.set_text(BUSES, &buses)
    }

    fn action(&mut self, host: &mut PanelHost<'_>, action: UiActionEvent<'_>) -> Result<(), PanelError> {
        let id = action
            .authored_id()
            .map_err(|error| PanelError::Ui(error.to_string()))?
            .to_string();
        if let Some(text) = action_text(&action)? {
            match id.as_str() {
                BUS_NAME => self.bus = text,
                BUS_VOLUME => self.volume = text,
                NEW_NAME => self.new_name = text,
                _ => {}
            }
            return Ok(());
        }
        if action.event.what() != (UiEventId::Click, UiEventPhase::End) {
            return Ok(());
        }
        host.document.clear_diagnostics();
        if let Err(message) = self.command(host, &id) {
            host.document.report(Diagnostic::error(None, message));
        }
        self.present(host)
    }
}

impl MixerPanel {
    fn command(&mut self, host: &mut PanelHost<'_>, id: &str) -> Result<(), String> {
        let text = host.document.text().to_string();
        let bus = self.bus.trim();
        let new_name = self.new_name.trim();
        match id {
            ADD => {
                let edits = plan_add_bus(&text, new_name).map_err(|error| error.to_string())?;
                host.document
                    .edit_fields(&format!("Add bus {new_name}"), &edits)
                    .map_err(|error| error.to_string())?;
            }
            SET_VOLUME => {
                let volume = self
                    .volume
                    .trim()
                    .parse::<f32>()
                    .map_err(|_| format!("'{}' is not a volume in dB.", self.volume))?;
                let edits = plan_set_volume(&text, bus, volume).map_err(|error| error.to_string())?;
                host.document
                    .edit_fields(&format!("Set {bus} volume"), &edits)
                    .map_err(|error| error.to_string())?;
            }
            RENAME => {
                let edits = plan_rename_bus(&text, bus, new_name).map_err(|error| error.to_string())?;
                rename_everywhere(host.document, bus, new_name, &edits)?;
            }
            REMOVE => {
                let buses = project_buses().map_err(|error| error.to_string())?;
                let edits = plan_remove_bus(&text, &buses, bus).map_err(|error| error.to_string())?;
                host.document
                    .edit_fields(&format!("Remove bus {bus}"), &edits)
                    .map_err(|error| error.to_string())?;
            }
            _ => {}
        }
        Ok(())
    }
}

/// Rename a bus in the mixer and in every event and snapshot that names it, as
/// one undo step. If any document refuses, the step is undone whole, so the
/// project never holds a half-renamed bus.
fn rename_everywhere(mixer: &mut DocumentSession, bus: &str, name: &str, edits: &[FieldEdit]) -> Result<(), String> {
    let label = format!("Rename bus {bus} to {name}");
    let group = UndoGroup::begin(&label).map_err(|error| error.to_string())?;
    if !mixer.edit_fields(&label, edits).map_err(|error| error.to_string())? {
        return group.end().map_err(|error| error.to_string());
    }
    let renamed = rename_in_documents(bus, name, &label);
    group.end().map_err(|error| error.to_string())?;
    let Err(message) = renamed else {
        return Ok(());
    };
    host::undo().map_err(|error| error.to_string())?;
    mixer.reload().map_err(|error| error.to_string())?;
    Err(format!("The rename was undone: {message}"))
}

fn rename_in_documents(bus: &str, name: &str, label: &str) -> Result<(), String> {
    for asset in host::assets_under("assets").map_err(|error| error.to_string())? {
        if !asset.path.ends_with(".acaciadata") {
            continue;
        }
        let mut document = DocumentSession::open_asset(&asset.id, &asset.path)
            .map_err(|message| format!("{}: {message}", asset.path))?;
        match document.data_type() {
            EVENT_DATA_TYPE => document
                .stage(|event: &mut AudioEvent| {
                    if event.bus == bus {
                        event.bus = name.to_string();
                    }
                })
                .map_err(|error| error.to_string())?,
            SNAPSHOT_DATA_TYPE => document
                .stage(|snapshot: &mut SnapshotData| {
                    for (volume_bus, _) in &mut snapshot.bus_volumes {
                        if volume_bus == bus {
                            *volume_bus = name.to_string();
                        }
                    }
                })
                .map_err(|error| error.to_string())?,
            _ => continue,
        }
        if !document.save(label).map_err(|error| error.to_string())? {
            let reasons = document
                .diagnostics()
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("; ");
            return Err(format!("{}: {reasons}", asset.path));
        }
    }
    Ok(())
}
