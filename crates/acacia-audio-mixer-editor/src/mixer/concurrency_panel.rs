//! The concurrency page: the groups the mixer declares, and what conflicts in them
//! or with the project's events.

use acacia_audio::ConcurrencySettings;
use acacia_editor_rs::ui::presentation::UiActionEvent;

use acacia_audio_session_editor::audio_panel;
use acacia_audio_session_editor::catalog::project_events;
use acacia_audio_session_editor::document::{
    AudioPanel, DocumentSession, FormAudioPanel, FormInputs, PanelError, PanelHost, form_action,
};

use super::concurrency::{
    group_problems, group_settings, groups_text, parse_ducking_mode, parse_rule, parse_steal_shape, plan_remove_group,
    plan_set_group,
};
use acacia_audio_session_editor::catalog::MIXER_DATA_TYPE;
use acacia_audio_session_editor::catalog::load_mixer;

const GROUPS: &str = "mixer-concurrency-groups";
const PROBLEMS: &str = "mixer-concurrency-problems";

const NAME: &str = "mixer-concurrency-name";
const MAX_COUNT: &str = "mixer-concurrency-max-count";
const RULE: &str = "mixer-concurrency-rule";
const OWNER: &str = "mixer-concurrency-owner";
const RETRIGGER: &str = "mixer-concurrency-retrigger";
const FADE: &str = "mixer-concurrency-fade";
const SHAPE: &str = "mixer-concurrency-shape";
const DUCK_SCALE: &str = "mixer-concurrency-duck-scale";
const DUCK_MODE: &str = "mixer-concurrency-duck-mode";
const DUCK_ATTACK: &str = "mixer-concurrency-duck-attack";
const DUCK_RECOVERY: &str = "mixer-concurrency-duck-recovery";
const DUCK_RECOVERS: &str = "mixer-concurrency-duck-recovers";

const SET: &str = "mixer-concurrency-set";
const REMOVE: &str = "mixer-concurrency-remove";

acacia_editor_rs::package_asset!("mixer/concurrency.html");

audio_panel! {
    id: "acacia-audio.mixer.concurrency",
    title: "Concurrency",
    data_type: MIXER_DATA_TYPE,
    document: "package://acacia-audio/mixer/concurrency.html",
    landmark: GROUPS,
    order: 7,
    actions: &[
        NAME, MAX_COUNT, RULE, OWNER, RETRIGGER, FADE, SHAPE, DUCK_SCALE, DUCK_MODE, DUCK_ATTACK,
        DUCK_RECOVERY, DUCK_RECOVERS, SET, REMOVE,
    ],
    make: || Box::<ConcurrencyPanel>::default(),
}

#[derive(Default)]
struct ConcurrencyPanel {
    inputs: FormInputs,
}

impl ConcurrencyPanel {
    fn typed(&self, id: &str) -> &str {
        self.inputs.typed(id)
    }

    fn name(&self) -> Result<&str, String> {
        match self.typed(NAME) {
            "" => Err("Name the concurrency group.".to_string()),
            name => Ok(name),
        }
    }

    /// Parse the field `id` over `value`. A field left blank keeps what it holds.
    fn overlay<T: std::str::FromStr>(&self, id: &str, value: &mut T) -> Result<(), String> {
        self.inputs.overlay_parse(id, value).map_err(|error| error.to_string())
    }

    /// The group's settings with what is typed over them. A field left blank keeps
    /// what the file holds, or the runtime's default.
    fn candidate(&self, text: &str, name: &str) -> Result<ConcurrencySettings, String> {
        let mut settings = group_settings(&load_mixer(text).map_err(|error| error.to_string())?, name);
        self.overlay(MAX_COUNT, &mut settings.max_count)?;
        self.overlay(OWNER, &mut settings.limit_to_owner)?;
        self.overlay(RETRIGGER, &mut settings.retrigger_seconds)?;
        self.overlay(FADE, &mut settings.steal_fade.seconds)?;
        self.overlay(DUCK_SCALE, &mut settings.ducking.volume_scale)?;
        self.overlay(DUCK_ATTACK, &mut settings.ducking.attack_seconds)?;
        self.overlay(DUCK_RECOVERY, &mut settings.ducking.recovery_seconds)?;
        self.overlay(DUCK_RECOVERS, &mut settings.ducking.can_recover)?;
        if !self.typed(RULE).is_empty() {
            settings.rule = parse_rule(self.typed(RULE)).map_err(|error| error.to_string())?;
        }
        if !self.typed(SHAPE).is_empty() {
            settings.steal_fade.shape = parse_steal_shape(self.typed(SHAPE)).map_err(|error| error.to_string())?;
        }
        if !self.typed(DUCK_MODE).is_empty() {
            settings.ducking.mode = parse_ducking_mode(self.typed(DUCK_MODE)).map_err(|error| error.to_string())?;
        }
        Ok(settings)
    }

    fn command(&self, document: &mut DocumentSession, id: &str) -> Result<(), String> {
        match id {
            SET => {
                let name = self.name()?;
                let settings = self.candidate(document.text(), name)?;
                let edits = plan_set_group(document.text(), name, settings).map_err(|error| error.to_string())?;
                document
                    .edit_fields(&format!("Set the concurrency group {name}"), &edits)
                    .map_err(|error| error.to_string())?;
            }
            REMOVE => {
                let name = self.name()?;
                let edits = plan_remove_group(document.text(), name).map_err(|error| error.to_string())?;
                document
                    .edit_fields(&format!("Remove the concurrency group {name}"), &edits)
                    .map_err(|error| error.to_string())?;
            }
            _ => {}
        }
        Ok(())
    }
}

impl AudioPanel for ConcurrencyPanel {
    fn present(&mut self, host: &mut PanelHost<'_>) -> Result<(), PanelError> {
        host.set_text(GROUPS, &groups_text(host.document.text()))?;
        let problems = match load_mixer(host.document.text()) {
            Ok(config) => {
                let (events, unreadable) = project_events()?;
                let mut lines = group_problems(&config, &events);
                lines.extend(unreadable);
                lines.join("\n")
            }
            Err(_) => String::new(),
        };
        host.set_text(PROBLEMS, &problems)
    }

    fn action(&mut self, host: &mut PanelHost<'_>, action: UiActionEvent<'_>) -> Result<(), PanelError> {
        form_action(self, host, action)
    }
}

impl FormAudioPanel for ConcurrencyPanel {
    fn form_input(&mut self, _host: &mut PanelHost<'_>, id: &str, value: String) -> Result<bool, PanelError> {
        self.inputs.insert(id.to_owned(), value);
        Ok(false)
    }

    fn form_command(&mut self, host: &mut PanelHost<'_>, id: &str) -> Result<(), PanelError> {
        self.command(host.document, id).map_err(PanelError::InvalidInput)
    }
}
