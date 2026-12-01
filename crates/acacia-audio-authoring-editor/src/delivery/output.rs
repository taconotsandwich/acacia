//! What a mix feeds besides the main output: secondary outputs, the ambisonic
//! order, audio objects and haptic buses. The rows are the project's mixer
//! settings, so they undo like the mixer's edits and the engine is what checks
//! them.

use std::collections::BTreeMap;
use std::str::FromStr;

use acacia_audio::{AmbisonicOrder, AudioConfig, AudioObjectConfig, EnvelopeMode, EnvelopeOptions, Spatializer};
use acacia_audio_mixer::{config::HapticBusRow, config::SecondaryOutputRow};
use acacia_editor_rs::ui::presentation::UiActionEvent;
use acacia_editor_rs::ui::{UiEventId, UiEventPhase};

use acacia_audio_session_editor::audio_panel;
use acacia_audio_session_editor::catalog::{MIXER_DATA_TYPE, load_mixer};
use acacia_audio_session_editor::document::{AudioPanel, Diagnostic, PanelHost, action_text};

use engine::check_rows;
use plans::{
    plan_clear_objects, plan_haptic, plan_objects, plan_order, plan_remove_haptic, plan_remove_secondary,
    plan_secondary,
};

mod engine;
mod plans;

const ROWS: &str = "output-rows";
const CHECK: &str = "output-check";
const SECONDARY_NAME: &str = "output-secondary-name";
const SECONDARY_BUS: &str = "output-secondary-bus";
const SECONDARY_DEVICE: &str = "output-secondary-device";
const SECONDARY_BACKEND: &str = "output-secondary-backend";
const SECONDARY_VOLUME: &str = "output-secondary-volume";
const SECONDARY_SET: &str = "output-secondary-set";
const SECONDARY_REMOVE: &str = "output-secondary-remove";
const ORDER: &str = "output-ambisonic-order";
const ORDER_SET: &str = "output-ambisonic-set";
const OBJECTS_BUS: &str = "output-objects-bus";
const OBJECTS_MAX: &str = "output-objects-max";
const OBJECTS_FALLBACK: &str = "output-objects-fallback";
const OBJECTS_SET: &str = "output-objects-set";
const OBJECTS_CLEAR: &str = "output-objects-clear";
const HAPTIC_BUS: &str = "output-haptic-bus";
const HAPTIC_DEVICE: &str = "output-haptic-device";
const HAPTIC_LOW: &str = "output-haptic-low";
const HAPTIC_HIGH: &str = "output-haptic-high";
const HAPTIC_ATTACK: &str = "output-haptic-attack";
const HAPTIC_RELEASE: &str = "output-haptic-release";
const HAPTIC_HOP: &str = "output-haptic-hop";
const HAPTIC_MODE: &str = "output-haptic-mode";
const HAPTIC_SET: &str = "output-haptic-set";
const HAPTIC_REMOVE: &str = "output-haptic-remove";

acacia_editor_rs::package_asset!("delivery/output.html");

audio_panel! {
    id: "acacia-audio.delivery.output",
    title: "Outputs and Haptics",
    data_type: MIXER_DATA_TYPE,
    document: "package://acacia-audio/delivery/output.html",
    landmark: ROWS,
    order: 50,
    actions: &[
        SECONDARY_NAME,
        SECONDARY_BUS,
        SECONDARY_DEVICE,
        SECONDARY_BACKEND,
        SECONDARY_VOLUME,
        SECONDARY_SET,
        SECONDARY_REMOVE,
        ORDER,
        ORDER_SET,
        OBJECTS_BUS,
        OBJECTS_MAX,
        OBJECTS_FALLBACK,
        OBJECTS_SET,
        OBJECTS_CLEAR,
        HAPTIC_BUS,
        HAPTIC_DEVICE,
        HAPTIC_LOW,
        HAPTIC_HIGH,
        HAPTIC_ATTACK,
        HAPTIC_RELEASE,
        HAPTIC_HOP,
        HAPTIC_MODE,
        HAPTIC_SET,
        HAPTIC_REMOVE,
    ],
    make: || Box::<OutputPanel>::default(),
}

#[derive(Default)]
struct OutputPanel {
    /// What each input holds, by its id.
    inputs: BTreeMap<String, String>,
}

impl AudioPanel for OutputPanel {
    fn present(&mut self, host: &mut PanelHost<'_>) -> Result<(), String> {
        let config = load_mixer(host.document.text())?;
        host.set_text(ROWS, &rows_text(&config))?;
        let check = match check_rows(&config) {
            Ok(()) => "The engine takes these rows.".to_owned(),
            Err(refusal) => refusal,
        };
        host.set_text(CHECK, &check)
    }

    fn action(&mut self, host: &mut PanelHost<'_>, action: UiActionEvent<'_>) -> Result<(), String> {
        let id = action.authored_id()?.to_string();
        if let Some(text) = action_text(&action)? {
            self.inputs.insert(id, text);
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

impl OutputPanel {
    fn command(&self, host: &mut PanelHost<'_>, id: &str) -> Result<(), String> {
        let config = load_mixer(host.document.text())?;
        let plan = match id {
            SECONDARY_SET => plan_secondary(&config, self.secondary_row()?)?,
            SECONDARY_REMOVE => plan_remove_secondary(&config, self.input(SECONDARY_NAME))?,
            ORDER_SET => {
                let order = self.number(ORDER, AmbisonicOrder::default().0, "an order")?;
                plan_order(AmbisonicOrder(order))?
            }
            OBJECTS_SET => plan_objects(&config, self.objects_row()?)?,
            OBJECTS_CLEAR => plan_clear_objects(&config)?,
            HAPTIC_SET => plan_haptic(&config, self.haptic_row()?)?,
            HAPTIC_REMOVE => plan_remove_haptic(&config, self.input(HAPTIC_BUS))?,
            _ => return Ok(()),
        };
        host.document.edit_fields(&plan.label, &plan.edits)?;
        Ok(())
    }

    fn input(&self, id: &str) -> &str {
        self.inputs.get(id).map_or("", |text| text.trim())
    }

    /// The number in an input, or `blank` when the input is empty.
    fn number<T: FromStr>(&self, id: &str, blank: T, what: &str) -> Result<T, String> {
        let text = self.input(id);
        if text.is_empty() {
            return Ok(blank);
        }
        text.parse().map_err(|_| format!("'{text}' is not {what}."))
    }

    fn secondary_row(&self) -> Result<SecondaryOutputRow, String> {
        Ok(SecondaryOutputRow {
            name: self.input(SECONDARY_NAME).to_owned(),
            bus: self.input(SECONDARY_BUS).to_owned(),
            device: self.input(SECONDARY_DEVICE).to_owned(),
            backend: self.input(SECONDARY_BACKEND).to_owned(),
            volume_db: self.number(SECONDARY_VOLUME, 0.0, "a volume in dB")?,
        })
    }

    fn objects_row(&self) -> Result<AudioObjectConfig, String> {
        let fallback = match self.input(OBJECTS_FALLBACK) {
            "" | "Panning" => Spatializer::Panning,
            "Hrtf" => Spatializer::Hrtf,
            other => return Err(format!("'{other}' is not Panning or Hrtf.")),
        };
        Ok(AudioObjectConfig {
            bus: self.input(OBJECTS_BUS).to_owned(),
            max_objects: self.number(OBJECTS_MAX, 0, "a number of objects")?,
            fallback,
        })
    }

    fn haptic_row(&self) -> Result<HapticBusRow, String> {
        let mode = match self.input(HAPTIC_MODE) {
            "" | "Peak" => EnvelopeMode::Peak,
            "Rms" => EnvelopeMode::Rms,
            other => return Err(format!("'{other}' is not Peak or Rms.")),
        };
        let blank = EnvelopeOptions::default();
        Ok(HapticBusRow {
            bus: self.input(HAPTIC_BUS).to_owned(),
            device: self.number(HAPTIC_DEVICE, 0, "a device number")?,
            low_gain: self.number(HAPTIC_LOW, 1.0, "a gain")?,
            high_gain: self.number(HAPTIC_HIGH, 1.0, "a gain")?,
            envelope: EnvelopeOptions {
                attack_ms: self.number(HAPTIC_ATTACK, blank.attack_ms, "a time in ms")?,
                release_ms: self.number(HAPTIC_RELEASE, blank.release_ms, "a time in ms")?,
                hop_size: self.number(HAPTIC_HOP, blank.hop_size, "a number of frames")?,
                mode,
            },
        })
    }
}

/// A blank device or backend is the default one.
fn or_default(text: &str) -> &str {
    if text.is_empty() { "default" } else { text }
}

/// One line for each row, in the order the file holds them.
fn rows_text(config: &AudioConfig) -> String {
    let mut lines = vec![format!("Ambisonic order {}", config.ambisonic_order.0)];
    lines.extend(config.secondary_outputs.iter().map(|row| {
        format!(
            "Secondary output {} on {}: device {}, backend {}, {} dB",
            row.name,
            row.bus,
            or_default(&row.device),
            or_default(&row.backend),
            row.volume_db
        )
    }));
    lines.extend(config.audio_objects.iter().map(|row| {
        format!(
            "Audio objects on {}: up to {}, then {:?}",
            row.bus, row.max_objects, row.fallback
        )
    }));
    lines.extend(config.haptic_buses.iter().map(|row| {
        format!(
            "Haptic bus {}: device {}, low {}, high {}, attack {} ms, release {} ms, hop {}, {:?}",
            row.bus,
            row.device,
            row.low_gain,
            row.high_gain,
            row.envelope.attack_ms,
            row.envelope.release_ms,
            row.envelope.hop_size,
            row.envelope.mode
        )
    }));
    lines.join("\n")
}

#[cfg(test)]
#[path = "../tests/delivery/output.rs"]
mod tests;
