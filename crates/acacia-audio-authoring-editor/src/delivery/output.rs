//! What a mix feeds besides the main output: secondary outputs, the ambisonic
//! order, audio objects and haptic buses. The rows are the project's mixer
//! settings, so they undo like the mixer's edits and the engine is what checks
//! them.

use acacia_audio::{
    AmbisonicOrder, AudioMixerSettings, AudioObjectConfig, AudioSpatializer, EnvelopeMode, EnvelopeOptions,
};
use acacia_audio_mixer::{config::HapticBusRow, config::SecondaryOutputRow};
use acacia_editor_rs::ui::presentation::UIActionEvent;

use acacia_audio_session_editor::audio_panel;
use acacia_audio_session_editor::catalog::{MIXER_DATA_TYPE, load_mixer};
use acacia_audio_session_editor::document::{
    AudioPanel, FormAudioPanel, FormInputs, PanelError, PanelHost, form_action,
};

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
    inputs: FormInputs,
}

impl AudioPanel for OutputPanel {
    fn present(&mut self, host: &mut PanelHost<'_>) -> Result<(), PanelError> {
        let config = load_mixer(host.document.text())?;
        host.set_text(ROWS, &rows_text(&config))?;
        let check = match check_rows(&config) {
            Ok(()) => "The engine takes these rows.".to_owned(),
            Err(refusal) => refusal,
        };
        host.set_text(CHECK, &check)
    }

    fn action(&mut self, host: &mut PanelHost<'_>, action: UIActionEvent<'_>) -> Result<(), PanelError> {
        form_action(self, host, action)
    }
}

impl FormAudioPanel for OutputPanel {
    fn form_input(&mut self, _host: &mut PanelHost<'_>, id: &str, value: String) -> Result<bool, PanelError> {
        self.inputs.insert(id.to_owned(), value);
        Ok(false)
    }

    fn form_command(&mut self, host: &mut PanelHost<'_>, id: &str) -> Result<(), PanelError> {
        self.command(host, id)
    }
}

impl OutputPanel {
    fn command(&self, host: &mut PanelHost<'_>, id: &str) -> Result<(), PanelError> {
        let config = load_mixer(host.document.text())?;
        let plan = match id {
            SECONDARY_SET => plan_secondary(&config, self.secondary_row()?).map_err(PanelError::InvalidInput)?,
            SECONDARY_REMOVE => {
                plan_remove_secondary(&config, self.input(SECONDARY_NAME)).map_err(PanelError::InvalidInput)?
            }
            ORDER_SET => {
                let order = self.inputs.parse_or(ORDER, AmbisonicOrder::default().0, "an order")?;
                plan_order(AmbisonicOrder(order)).map_err(PanelError::InvalidInput)?
            }
            OBJECTS_SET => plan_objects(&config, self.objects_row()?).map_err(PanelError::InvalidInput)?,
            OBJECTS_CLEAR => plan_clear_objects(&config).map_err(PanelError::InvalidInput)?,
            HAPTIC_SET => plan_haptic(&config, self.haptic_row()?).map_err(PanelError::InvalidInput)?,
            HAPTIC_REMOVE => plan_remove_haptic(&config, self.input(HAPTIC_BUS)).map_err(PanelError::InvalidInput)?,
            _ => return Ok(()),
        };
        host.document.edit_fields(&plan.label, &plan.edits)?;
        Ok(())
    }

    fn input(&self, id: &str) -> &str {
        self.inputs.typed(id)
    }

    fn secondary_row(&self) -> Result<SecondaryOutputRow, PanelError> {
        Ok(SecondaryOutputRow {
            name: self.input(SECONDARY_NAME).to_owned(),
            bus: self.input(SECONDARY_BUS).to_owned(),
            device: self.input(SECONDARY_DEVICE).to_owned(),
            backend: self.input(SECONDARY_BACKEND).to_owned(),
            volume_db: self.inputs.parse_or(SECONDARY_VOLUME, 0.0, "a volume in dB")?,
        })
    }

    fn objects_row(&self) -> Result<AudioObjectConfig, PanelError> {
        let fallback = match self.input(OBJECTS_FALLBACK) {
            "" | "Panning" => AudioSpatializer::Panning,
            "Hrtf" => AudioSpatializer::Hrtf,
            other => return Err(PanelError::InvalidInput(format!("'{other}' is not Panning or Hrtf."))),
        };
        Ok(AudioObjectConfig {
            bus: self.input(OBJECTS_BUS).to_owned(),
            max_objects: self.inputs.parse_or(OBJECTS_MAX, 0, "a number of objects")?,
            fallback,
        })
    }

    fn haptic_row(&self) -> Result<HapticBusRow, PanelError> {
        let mode = match self.input(HAPTIC_MODE) {
            "" | "Peak" => EnvelopeMode::Peak,
            "Rms" => EnvelopeMode::Rms,
            other => return Err(PanelError::InvalidInput(format!("'{other}' is not Peak or Rms."))),
        };
        let blank = EnvelopeOptions::default();
        Ok(HapticBusRow {
            bus: self.input(HAPTIC_BUS).to_owned(),
            device: self.inputs.parse_or(HAPTIC_DEVICE, 0, "a device number")?,
            low_gain: self.inputs.parse_or(HAPTIC_LOW, 1.0, "a gain")?,
            high_gain: self.inputs.parse_or(HAPTIC_HIGH, 1.0, "a gain")?,
            envelope: EnvelopeOptions {
                attack_ms: self.inputs.parse_or(HAPTIC_ATTACK, blank.attack_ms, "a time in ms")?,
                release_ms: self.inputs.parse_or(HAPTIC_RELEASE, blank.release_ms, "a time in ms")?,
                hop_size: self.inputs.parse_or(HAPTIC_HOP, blank.hop_size, "a number of frames")?,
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
fn rows_text(config: &AudioMixerSettings) -> String {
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
