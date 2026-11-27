//! The state group page: its states, the snapshots they hold and the table of
//! fades between them.

use std::collections::HashMap;

use acacia_audio::AudioStateGroup;
use acacia_editor_rs::UiAction;
use acacia_editor_rs::ui::{UiEventId, UiEventPhase};

use acacia_audio_session_editor::audio_panel;
use acacia_audio_session_editor::catalog::SNAPSHOT_DATA_TYPE;
use acacia_audio_session_editor::document::{
    AudioPanel, Diagnostic, DocumentSession, PanelHost, action_text, host,
};

use super::state_group::{
    parse_fade, plan_add_state, plan_map_snapshot, plan_remove_state, plan_remove_transition,
    plan_rename_state, plan_set_default_state, plan_set_default_transition, plan_set_transition,
    states_text, transitions_text,
};

use acacia_audio_session_editor::catalog::STATE_GROUP_DATA_TYPE;

const STATES: &str = "mixer-state-group-states";
const TRANSITIONS: &str = "mixer-state-group-transitions";

const STATE: &str = "mixer-state-group-state";
const RENAME_TO: &str = "mixer-state-group-rename-to";
const SNAPSHOT: &str = "mixer-state-group-snapshot";
const FROM: &str = "mixer-state-group-from";
const TO: &str = "mixer-state-group-to";
const SECONDS: &str = "mixer-state-group-seconds";
const SHAPE: &str = "mixer-state-group-shape";

const ADD: &str = "mixer-state-group-add";
const REMOVE: &str = "mixer-state-group-remove";
const RENAME: &str = "mixer-state-group-rename";
const MAKE_DEFAULT: &str = "mixer-state-group-make-default";
const MAP: &str = "mixer-state-group-map";
const CLEAR_MAP: &str = "mixer-state-group-clear-map";
const SET_TRANSITION: &str = "mixer-state-group-set-transition";
const REMOVE_TRANSITION: &str = "mixer-state-group-remove-transition";
const SET_DEFAULT_FADE: &str = "mixer-state-group-set-default-fade";

acacia_editor_rs::package_asset!("mixer/state_group.html");

audio_panel! {
    id: "acacia-audio.mixer.state-group",
    title: "State Group",
    data_type: STATE_GROUP_DATA_TYPE,
    document: "package://acacia-audio/mixer/state_group.html",
    landmark: STATES,
    order: 0,
    actions: &[
        STATE, RENAME_TO, SNAPSHOT, FROM, TO, SECONDS, SHAPE, ADD, REMOVE, RENAME, MAKE_DEFAULT,
        MAP, CLEAR_MAP, SET_TRANSITION, REMOVE_TRANSITION, SET_DEFAULT_FADE,
    ],
    make: || Box::<StateGroupPanel>::default(),
}

/// The key of the snapshot at `typed`, a project path with or without its
/// scheme, or why there is none.
fn snapshot_reference(typed: &str) -> Result<String, String> {
    let path = typed.strip_prefix("project://").unwrap_or(typed);
    let path = path.split('#').next().unwrap_or(path);
    if path.is_empty() {
        return Err("Name the snapshot's path.".to_string());
    }
    let asset = host::asset_at_path(path)?.ok_or_else(|| format!("No asset is at {path}."))?;
    let document = DocumentSession::open_asset(&asset.id, &asset.path)?;
    if document.data_type() != SNAPSHOT_DATA_TYPE {
        return Err(format!("{path} is not a snapshot."));
    }
    Ok(format!("project://{path}"))
}

#[derive(Default)]
struct StateGroupPanel {
    typed: HashMap<String, String>,
}

impl StateGroupPanel {
    fn typed(&self, id: &str) -> &str {
        self.typed.get(id).map_or("", |value| value.trim())
    }

    /// The labelled text a command leaves the document with.
    fn plan(&self, text: &str, id: &str) -> Result<(String, String), String> {
        let state = self.typed(STATE);
        let (from, to) = (self.typed(FROM), self.typed(TO));
        let fade = || parse_fade(self.typed(SECONDS), self.typed(SHAPE));
        Ok(match id {
            ADD => (format!("Add state {state}"), plan_add_state(text, state)?),
            REMOVE => (
                format!("Remove state {state}"),
                plan_remove_state(text, state)?,
            ),
            RENAME => {
                let name = self.typed(RENAME_TO);
                (
                    format!("Rename state {state} to {name}"),
                    plan_rename_state(text, state, name)?,
                )
            }
            MAKE_DEFAULT => (
                format!("Make {state} the default state"),
                plan_set_default_state(text, state)?,
            ),
            MAP => (
                format!("Map state {state} to a snapshot"),
                plan_map_snapshot(text, state, Some(snapshot_reference(self.typed(SNAPSHOT))?))?,
            ),
            CLEAR_MAP => (
                format!("Clear the snapshot of state {state}"),
                plan_map_snapshot(text, state, None)?,
            ),
            SET_TRANSITION => (
                format!("Set the fade from {from} to {to}"),
                plan_set_transition(text, from, to, fade()?)?,
            ),
            REMOVE_TRANSITION => (
                format!("Remove the fade from {from} to {to}"),
                plan_remove_transition(text, from, to)?,
            ),
            SET_DEFAULT_FADE => (
                "Set the default fade".to_string(),
                plan_set_default_transition(text, fade()?)?,
            ),
            _ => return Err(format!("{id} is not a state group command.")),
        })
    }
}

impl AudioPanel for StateGroupPanel {
    fn present(&mut self, host: &mut PanelHost<'_>) -> Result<(), String> {
        match host.document.read::<AudioStateGroup>() {
            Ok(group) => {
                let states = states_text(&group, |reference| snapshot_reference(reference).err());
                host.set_text(STATES, &states)?;
                host.set_text(TRANSITIONS, &transitions_text(&group))
            }
            Err(problem) => {
                host.set_text(STATES, &problem)?;
                host.set_text(TRANSITIONS, "")
            }
        }
    }

    fn action(&mut self, host: &mut PanelHost<'_>, action: UiAction<'_>) -> Result<(), String> {
        let id = action.authored_id()?.to_string();
        if let Some(value) = action_text(&action)? {
            self.typed.insert(id, value);
            return Ok(());
        }
        if action.event.what() != (UiEventId::Click, UiEventPhase::End) {
            return Ok(());
        }
        host.document.clear_diagnostics();
        let planned = self.plan(host.document.text(), &id);
        match planned {
            Ok((label, text)) => {
                host.document.set_text(text);
                host.document.save(&label)?;
            }
            Err(message) => host.document.report(Diagnostic::error(None, message)),
        }
        self.present(host)
    }
}
