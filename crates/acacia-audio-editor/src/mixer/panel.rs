//! The mixer panel: the declared buses, and the commands that change them.

use acacia_audio::{AudioEventDefinition, SnapshotData};
use acacia_bindgen::audio_bus_gen::{AudioBusEntry, load_audio_bus_config};
use acacia_editor_rs::ui::{UiEventId, UiEventPhase};
use acacia_editor_rs::{EditorContext, UiAction};

use crate::document::host;
use crate::document::{
    AudioPanel, Diagnostic, DocumentSession, FieldEdit, MIXER_SETTINGS_PATH, PanelHost, UndoGroup,
    action_text, audio_panel,
};
use crate::event::{EVENT_DATA_TYPE, SNAPSHOT_DATA_TYPE};

use super::plans::{load_mixer, plan_add_bus, plan_remove_bus, plan_rename_bus, plan_set_volume};

/// The `type` of the mixer's settings file.
pub const MIXER_DATA_TYPE: &str = "AudioMixerSettings";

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
    fn present(&mut self, host: &mut PanelHost<'_>) -> Result<(), String> {
        let config = load_mixer(host.document.text())?;
        let buses = std::iter::once(format!("Master {} dB", config.master.volume_db))
            .chain(config.buses.iter().map(|bus| {
                let parent = bus.parent.as_deref().unwrap_or(super::MASTER_BUS);
                format!("{} {} dB -> {parent}", bus.name, bus.volume_db)
            }))
            .collect::<Vec<_>>()
            .join("\n");
        host.set_text(BUSES, &buses)
    }

    fn action(&mut self, host: &mut PanelHost<'_>, action: UiAction<'_>) -> Result<(), String> {
        let id = action.authored_id()?.to_string();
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
                let edits = plan_add_bus(&text, new_name)?;
                host.document
                    .edit_fields(&format!("Add bus {new_name}"), &edits)?;
            }
            SET_VOLUME => {
                let volume = self
                    .volume
                    .trim()
                    .parse::<f32>()
                    .map_err(|_| format!("'{}' is not a volume in dB.", self.volume))?;
                let edits = plan_set_volume(&text, bus, volume)?;
                host.document
                    .edit_fields(&format!("Set {bus} volume"), &edits)?;
            }
            RENAME => {
                let edits = plan_rename_bus(&text, bus, new_name)?;
                rename_everywhere(host.document, bus, new_name, &edits)?;
            }
            REMOVE => {
                let edits = plan_remove_bus(&text, &resolved_buses()?, bus)?;
                host.document
                    .edit_fields(&format!("Remove bus {bus}"), &edits)?;
            }
            _ => {}
        }
        Ok(())
    }
}

pub(super) fn resolved_buses() -> Result<Vec<AudioBusEntry>, String> {
    let context = EditorContext::current()?;
    let root = context.project_root().ok_or("No project is open")?;
    load_audio_bus_config(&root.join(MIXER_SETTINGS_PATH)).map_err(|error| error.to_string())
}

/// Rename a bus in the mixer and in every event and snapshot that names it, as
/// one undo step. If any document refuses, the step is undone whole, so the
/// project never holds a half-renamed bus.
fn rename_everywhere(
    mixer: &mut DocumentSession,
    bus: &str,
    name: &str,
    edits: &[FieldEdit],
) -> Result<(), String> {
    let label = format!("Rename bus {bus} to {name}");
    let group = UndoGroup::begin(&label)?;
    if !mixer.edit_fields(&label, edits)? {
        return group.end();
    }
    let renamed = rename_in_documents(bus, name, &label);
    group.end()?;
    let Err(message) = renamed else {
        return Ok(());
    };
    host::undo()?;
    mixer.reload()?;
    Err(format!("The rename was undone: {message}"))
}

fn rename_in_documents(bus: &str, name: &str, label: &str) -> Result<(), String> {
    for asset in host::assets_under("assets")? {
        if !asset.path.ends_with(".acaciadata") {
            continue;
        }
        let mut document = DocumentSession::open_asset(&asset.id, &asset.path)
            .map_err(|message| format!("{}: {message}", asset.path))?;
        match document.data_type() {
            EVENT_DATA_TYPE => document.stage(|event: &mut AudioEventDefinition| {
                if event.bus == bus {
                    event.bus = name.to_string();
                }
            })?,
            SNAPSHOT_DATA_TYPE => document.stage(|snapshot: &mut SnapshotData| {
                for (volume_bus, _) in &mut snapshot.bus_volumes {
                    if volume_bus == bus {
                        *volume_bus = name.to_string();
                    }
                }
            })?,
            _ => continue,
        }
        if !document.save(label)? {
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
