//! The document that holds early reflection settings, and its panel. A running
//! game reads the document itself, and a live edit holds until it next changes.

use std::str::FromStr;

use acacia_audio::AudioReflectSettings;
use acacia_editor_rs::ui::presentation::UiActionEvent;
use acacia_editor_rs::ui::{UiEventId, UiEventPhase};
use serde::{Deserialize, Serialize};

use acacia_audio_session_editor::document::{AudioPanel, Diagnostic, PanelHost, action_text, parse_valid};
use acacia_audio_session_editor::{audio_panel, document_check};

pub(super) const REFLECT_DATA_TYPE: &str = "acacia.audio.audioreflectsettings";
/// A project has one set of settings, so the hub opens this one document.
pub(super) const REFLECT_NAME: &str = "reflections";
pub(super) const REFLECT_PATH: &str = AudioReflectSettings::DOCUMENT_PATH;

const ENABLED: &str = "reflect-enabled";
const MAX_ORDER: &str = "reflect-max-order";
const MAX_REFLECTIONS: &str = "reflect-max-reflections";
const MAX_DISTANCE: &str = "reflect-max-distance";
const LEVEL: &str = "reflect-level";

acacia_editor_rs::package_asset!("spatial/reflect.html");

audio_panel! {
    id: "acacia-audio.spatial.reflect",
    title: "Reflections",
    data_type: REFLECT_DATA_TYPE,
    document: "package://acacia-audio/spatial/reflect.html",
    landmark: ENABLED,
    order: 0,
    actions: &[ENABLED, MAX_ORDER, MAX_REFLECTIONS, MAX_DISTANCE, LEVEL],
    make: || Box::new(ReflectPanel),
}

fn check(text: &str) -> Vec<Diagnostic> {
    parse_valid(text, AudioReflectSettings::validate)
        .err()
        .into_iter()
        .collect()
}

document_check!(REFLECT_DATA_TYPE, check);

/// The text of a new document, which holds what the runtime starts with.
pub(super) fn reflect_template() -> String {
    format!("type = \"{REFLECT_DATA_TYPE}\"\n")
}

/// The document as it is authored. `AudioReflectSettings` holds `f32`s, which
/// would widen on their way into the file.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Authored {
    pub(super) enabled: bool,
    pub(super) max_order: u8,
    pub(super) max_reflections: u16,
    pub(super) max_distance: f64,
    pub(super) level_db: f64,
}

impl Default for Authored {
    fn default() -> Self {
        let start = AudioReflectSettings::default();
        Self {
            enabled: start.enabled,
            max_order: start.max_order,
            max_reflections: start.max_reflections,
            max_distance: f64::from(start.max_distance),
            level_db: f64::from(start.level_db),
        }
    }
}

impl Authored {
    /// Take `text` as the value of the field `id`. False when it cannot hold it.
    pub(super) fn take(&mut self, id: &str, text: &str) -> bool {
        fn parsed<T: FromStr>(field: &mut T, text: &str) -> bool {
            text.parse().map(|value| *field = value).is_ok()
        }
        match id {
            MAX_ORDER => parsed(&mut self.max_order, text),
            MAX_REFLECTIONS => parsed(&mut self.max_reflections, text),
            MAX_DISTANCE => parsed(&mut self.max_distance, text),
            LEVEL => parsed(&mut self.level_db, text),
            _ => false,
        }
    }
}

fn switch_text(enabled: bool) -> &'static str {
    if enabled { "On" } else { "Off" }
}

struct ReflectPanel;

use acacia_audio_session_editor::document::PanelError;

impl AudioPanel for ReflectPanel {
    fn present(&mut self, host: &mut PanelHost<'_>) -> Result<(), PanelError> {
        let settings: Authored = host.document.read()?;
        host.set_text(ENABLED, switch_text(settings.enabled))?;
        host.set_text(MAX_ORDER, &settings.max_order.to_string())?;
        host.set_text(MAX_REFLECTIONS, &settings.max_reflections.to_string())?;
        host.set_text(MAX_DISTANCE, &settings.max_distance.to_string())?;
        host.set_text(LEVEL, &settings.level_db.to_string())
    }

    fn action(&mut self, host: &mut PanelHost<'_>, action: UiActionEvent<'_>) -> Result<(), PanelError> {
        let id = action
            .authored_id()
            .map_err(|error| PanelError::Ui(error.to_string()))?
            .to_string();
        if let Some(text) = action_text(&action)? {
            return edit(host, &id, &text);
        }
        if id != ENABLED || action.event.what() != (UiEventId::Click, UiEventPhase::End) {
            return Ok(());
        }
        let mut enabled = false;
        host.document.stage(|settings: &mut Authored| {
            settings.enabled = !settings.enabled;
            enabled = settings.enabled;
        })?;
        host.set_text(ENABLED, switch_text(enabled))
    }
}

fn edit(host: &mut PanelHost<'_>, id: &str, text: &str) -> Result<(), PanelError> {
    let mut taken = false;
    host.document
        .stage(|settings: &mut Authored| taken = settings.take(id, text))?;
    if !taken {
        host.document.report(Diagnostic::error(
            None,
            format!("'{text}' is not a value this field can hold."),
        ));
    }
    Ok(())
}
