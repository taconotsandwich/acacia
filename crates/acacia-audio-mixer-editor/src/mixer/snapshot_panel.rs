//! A snapshot's entries against the mixer, and an audition of its blend.
//!
//! Weights are what an activation is at, which a snapshot's file does not hold:
//! the page takes them for the audition and writes none.

use acacia_audio::AudioSnapshot;
use acacia_editor_rs::ui::presentation::UIActionEvent;

use acacia_audio_session_editor::audio_panel;
use acacia_audio_session_editor::catalog::SNAPSHOT_DATA_TYPE;
use acacia_audio_session_editor::document::{
    AudioPanel, DocumentSession, FormAudioPanel, FormInputs, MIXER_SETTINGS_PATH, PanelError, PanelHost, form_action,
    host,
};

use super::snapshot_mix::{
    Layer, audition, audition_text, entries_text, plan_remove_bus_volume, plan_remove_effect_value,
    plan_set_bus_volume, plan_set_effect_value,
};
use acacia_audio_session_editor::catalog::MIXER_CATEGORY;
use acacia_audio_session_editor::catalog::MIXER_DATA_TYPE;

const ENTRIES: &str = "mixer-snapshot-entries";
const RESULT: &str = "mixer-snapshot-result";

const BUS: &str = "mixer-snapshot-bus";
const VOLUME: &str = "mixer-snapshot-volume";
const SLOT: &str = "mixer-snapshot-slot";
const PARAMETER: &str = "mixer-snapshot-parameter";
const VALUE: &str = "mixer-snapshot-value";
const ENTRY: &str = "mixer-snapshot-entry";
const WEIGHT: &str = "mixer-snapshot-weight";
const LAYERS: &str = "mixer-snapshot-layers";

const SET_VOLUME: &str = "mixer-snapshot-set-volume";
const REMOVE_VOLUME: &str = "mixer-snapshot-remove-volume";
const SET_EFFECT: &str = "mixer-snapshot-set-effect";
const REMOVE_EFFECT: &str = "mixer-snapshot-remove-effect";
const AUDITION: &str = "mixer-snapshot-audition";

acacia_editor_rs::package_asset!("mixer/snapshot.html");

audio_panel! {
    id: "acacia-audio.mixer.snapshot",
    title: "Snapshot Mix",
    data_type: SNAPSHOT_DATA_TYPE,
    document: "package://acacia-audio/mixer/snapshot.html",
    landmark: ENTRIES,
    order: 900,
    actions: &[
        BUS, VOLUME, SLOT, PARAMETER, VALUE, ENTRY, WEIGHT, LAYERS, SET_VOLUME, REMOVE_VOLUME,
        SET_EFFECT, REMOVE_EFFECT, AUDITION,
    ],
    make: || Box::<SnapshotMixPanel>::default(),
}

/// The project's mixer as it stands.
fn mixer_text() -> Result<String, String> {
    let mixer = DocumentSession::open_settings(MIXER_CATEGORY, MIXER_SETTINGS_PATH, MIXER_DATA_TYPE)
        .map_err(|error| error.to_string())?;
    Ok(mixer.text().to_string())
}

/// `path=weight, path=weight`: the other snapshots an audition blends with.
fn other_layers(text: &str) -> Result<Vec<Layer>, String> {
    text.split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(|entry| {
            let (path, weight) = entry
                .rsplit_once('=')
                .ok_or_else(|| format!("'{entry}' is not path=weight."))?;
            let weight = weight
                .trim()
                .parse()
                .map_err(|_| format!("'{entry}' does not give a weight."))?;
            let path = path.trim();
            let asset = host::asset_at_path(path)
                .map_err(|error| error.to_string())?
                .ok_or_else(|| format!("No asset is at {path}."))?;
            let document = DocumentSession::open_asset(&asset.id, &asset.path).map_err(|error| error.to_string())?;
            if document.data_type() != SNAPSHOT_DATA_TYPE {
                return Err(format!("{path} is not a snapshot."));
            }
            Ok(Layer {
                snapshot: document.read().map_err(|error| error.to_string())?,
                weight,
            })
        })
        .collect()
}

#[derive(Default)]
struct SnapshotMixPanel {
    inputs: FormInputs,
    /// The text last auditioned and what came of it: what it says of any other
    /// text is no longer known.
    auditioned: Option<(String, String)>,
}

impl SnapshotMixPanel {
    fn typed(&self, id: &str) -> &str {
        self.inputs.typed(id)
    }

    fn position(&self, id: &str, what: &str) -> Result<usize, String> {
        self.inputs.parse_usize(id, what).map_err(|error| error.to_string())
    }

    fn number(&self, id: &str) -> Result<f64, String> {
        self.inputs
            .parse_f64_as(id, "a number")
            .map_err(|error| error.to_string())
    }

    /// The labelled text a command leaves the document with.
    fn plan(&self, text: &str, id: &str) -> Result<(String, String), String> {
        let entry = || self.position(ENTRY, "entry position");
        Ok(match id {
            SET_VOLUME => {
                let bus = self.typed(BUS);
                (
                    format!("Set the snapshot's volume on {bus}"),
                    plan_set_bus_volume(text, &mixer_text()?, bus, self.number(VOLUME)? as f32)
                        .map_err(|error| error.to_string())?,
                )
            }
            REMOVE_VOLUME => (
                "Remove a snapshot volume".to_string(),
                plan_remove_bus_volume(text, entry()?).map_err(|error| error.to_string())?,
            ),
            SET_EFFECT => {
                let bus = self.typed(BUS);
                let parameter = self.typed(PARAMETER);
                (
                    format!("Set the snapshot's {parameter} on {bus}"),
                    plan_set_effect_value(
                        text,
                        &mixer_text()?,
                        bus,
                        self.position(SLOT, "effect position")?,
                        parameter,
                        self.number(VALUE)?,
                    )
                    .map_err(|error| error.to_string())?,
                )
            }
            REMOVE_EFFECT => (
                "Remove a snapshot effect value".to_string(),
                plan_remove_effect_value(text, entry()?).map_err(|error| error.to_string())?,
            ),
            _ => return Err(format!("{id} is not a snapshot command.")),
        })
    }

    fn audition(&self, text: &str) -> Result<String, String> {
        let snapshot: AudioSnapshot = toml::from_str(text).map_err(|error| error.to_string())?;
        let weight = self.number(WEIGHT)? as f32;
        let mut layers = other_layers(self.typed(LAYERS))?;
        layers.push(Layer { snapshot, weight });
        Ok(audition_text(
            &audition(&mixer_text()?, &layers).map_err(|error| error.to_string())?,
        ))
    }

    fn command(&mut self, document: &mut DocumentSession, id: &str) -> Result<(), String> {
        if id == AUDITION {
            let result = self.audition(document.text())?;
            self.auditioned = Some((document.text().to_string(), result));
            return Ok(());
        }
        let (label, text) = self.plan(document.text(), id)?;
        document.set_text(text);
        document.save(&label).map_err(|error| error.to_string())?;
        Ok(())
    }
}

impl AudioPanel for SnapshotMixPanel {
    fn present(&mut self, host: &mut PanelHost<'_>) -> Result<(), PanelError> {
        let text = host.document.text().to_string();
        let entries = mixer_text()
            .and_then(|mixer| entries_text(&text, &mixer).map_err(|error| error.to_string()))
            .unwrap_or_else(|problem| problem);
        host.set_text(ENTRIES, &entries)?;
        let result = match &self.auditioned {
            Some((auditioned, result)) if *auditioned == text => result.as_str(),
            _ => "",
        };
        host.set_text(RESULT, result)
    }

    fn action(&mut self, host: &mut PanelHost<'_>, action: UIActionEvent<'_>) -> Result<(), PanelError> {
        form_action(self, host, action)
    }
}

impl FormAudioPanel for SnapshotMixPanel {
    fn form_input(&mut self, _host: &mut PanelHost<'_>, id: &str, value: String) -> Result<bool, PanelError> {
        self.inputs.insert(id.to_owned(), value);
        Ok(false)
    }

    fn form_command(&mut self, host: &mut PanelHost<'_>, id: &str) -> Result<(), PanelError> {
        self.command(host.document, id).map_err(PanelError::InvalidInput)
    }
}
