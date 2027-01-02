//! The routing page: the bus tree, sends, sidechains and VCAs of the mixer's
//! settings, what is wrong with them, and the commands that change them.

use acacia_audio::{AudioEventDefinition, AudioSnapshot};
use acacia_audio_mixer::config::AudioSidechainConfig;
use acacia_ui_api::UIEvent;

use acacia_audio_session_editor::audio_panel;
use acacia_audio_session_editor::catalog::{EVENT_DATA_TYPE, SNAPSHOT_DATA_TYPE};
use acacia_audio_session_editor::document::{
    AudioPanel, DocumentSession, FieldEdit, FormAudioPanel, FormInputs, PanelError, PanelHost, form_action, host,
};

use super::plans::plan_remove_bus;
use super::routing::{
    BusUse, Routing, SendChoice, parse_tap, plan_add_send, plan_add_vca, plan_clear_sidechain, plan_remove_send,
    plan_remove_vca, plan_set_parent, plan_set_send, plan_set_sidechain, plan_set_vca_member, removal_consequences,
    routing_problems,
};
use acacia_audio_session_editor::catalog::MIXER_DATA_TYPE;
use acacia_audio_session_editor::document::project_buses;

const TREE: &str = "mixer-routing-tree";
const SENDS: &str = "mixer-routing-sends";
const VCAS: &str = "mixer-routing-vcas";
const SIDECHAINS: &str = "mixer-routing-sidechains";
const RETIRED: &str = "mixer-routing-retired";
const PROBLEMS: &str = "mixer-routing-problems";
const CHECK: &str = "mixer-routing-check";
const REMOVAL: &str = "mixer-routing-removal";

const BUS: &str = "mixer-route-bus";
const PARENT: &str = "mixer-route-parent";
const VCA: &str = "mixer-route-vca";
const SEND_INDEX: &str = "mixer-send-index";
const SEND_SOURCE: &str = "mixer-send-source";
const SEND_TARGET: &str = "mixer-send-target";
const SEND_LEVEL: &str = "mixer-send-level";
const SEND_TAP: &str = "mixer-send-tap";
const KEY_BUS: &str = "mixer-sidechain-key";
const THRESHOLD: &str = "mixer-sidechain-threshold";
const RATIO: &str = "mixer-sidechain-ratio";
const ATTACK: &str = "mixer-sidechain-attack";
const RELEASE: &str = "mixer-sidechain-release";
const VCA_NAME: &str = "mixer-vca-name";
const VCA_VOLUME: &str = "mixer-vca-volume";

const SET_PARENT: &str = "mixer-route-set-parent";
const SET_VCA: &str = "mixer-route-set-vca";
const SHOW_REMOVAL: &str = "mixer-route-show-removal";
const REMOVE: &str = "mixer-route-remove";
const ADD_SEND: &str = "mixer-send-add";
const SET_SEND: &str = "mixer-send-set";
const REMOVE_SEND: &str = "mixer-send-remove";
const SET_SIDECHAIN: &str = "mixer-sidechain-set";
const CLEAR_SIDECHAIN: &str = "mixer-sidechain-clear";
const ADD_VCA: &str = "mixer-vca-add";
const REMOVE_VCA: &str = "mixer-vca-remove";

acacia_editor_rs::package_asset!("mixer/routing.html");

audio_panel! {
    id: "acacia-audio.mixer.routing",
    title: "Routing",
    data_type: MIXER_DATA_TYPE,
    document: "package://acacia-audio/mixer/routing.html",
    landmark: TREE,
    order: 2,
    actions: &[
        BUS, PARENT, VCA, SEND_INDEX, SEND_SOURCE, SEND_TARGET, SEND_LEVEL, SEND_TAP, KEY_BUS,
        THRESHOLD, RATIO, ATTACK, RELEASE, VCA_NAME, VCA_VOLUME, SET_PARENT, SET_VCA, SHOW_REMOVAL,
        REMOVE, ADD_SEND, SET_SEND, REMOVE_SEND, SET_SIDECHAIN, CLEAR_SIDECHAIN, ADD_VCA,
        REMOVE_VCA,
    ],
    make: || Box::<RoutingPanel>::default(),
}

#[derive(Default)]
struct RoutingPanel {
    inputs: FormInputs,
    check: String,
    removal: String,
}

/// The labelled edits of a command.
type Plan = (String, Vec<FieldEdit>);

impl AudioPanel for RoutingPanel {
    fn present(&mut self, host: &mut PanelHost<'_>) -> Result<(), PanelError> {
        let text = host.document.text().to_string();
        let problems = routing_problems(&text);
        host.set_text(
            PROBLEMS,
            &if problems.is_empty() {
                "No routing problems.".to_string()
            } else {
                problems.join("\n")
            },
        )?;
        host.set_text(CHECK, &self.check)?;
        host.set_text(REMOVAL, &self.removal)?;
        let Ok(routing) = Routing::of(&text) else {
            return Ok(());
        };
        host.set_text(TREE, &routing.tree())?;
        host.set_text(SENDS, &routing.sends_text())?;
        host.set_text(VCAS, &routing.vcas_text())?;
        host.set_text(SIDECHAINS, &routing.sidechains_text())?;
        host.set_text(RETIRED, &routing.retired_text())
    }

    fn action(&mut self, host: &mut PanelHost<'_>, action: &UIEvent) -> Result<(), PanelError> {
        form_action(self, host, action)
    }
}

impl FormAudioPanel for RoutingPanel {
    fn form_input(&mut self, host: &mut PanelHost<'_>, id: &str, value: String) -> Result<bool, PanelError> {
        self.inputs.insert(id.to_owned(), value);
        self.check = self.check_of(host.document.text(), id);
        Ok(true)
    }

    fn form_command(&mut self, host: &mut PanelHost<'_>, id: &str) -> Result<(), PanelError> {
        self.command(host.document, id).map_err(PanelError::InvalidInput)
    }
}

impl RoutingPanel {
    fn typed(&self, id: &str) -> &str {
        self.inputs.typed(id)
    }

    fn number(&self, id: &str, what: &str, blank: f32) -> Result<f32, String> {
        self.inputs
            .parse_or(id, blank, &format!("a {what}"))
            .map_err(|error| error.to_string())
    }

    fn send_index(&self) -> Result<usize, String> {
        let value = self.typed(SEND_INDEX);
        value
            .parse()
            .map_err(|_| format!("'{value}' is not the number of a send."))
    }

    fn send(&self) -> Result<SendChoice, String> {
        Ok(SendChoice {
            source: self.typed(SEND_SOURCE).to_string(),
            target: self.typed(SEND_TARGET).to_string(),
            level: self.number(SEND_LEVEL, "send level", 1.0)?,
            tap: parse_tap(self.typed(SEND_TAP)).map_err(|error| error.to_string())?,
        })
    }

    fn sidechain(&self) -> Result<AudioSidechainConfig, String> {
        let defaults = AudioSidechainConfig::default();
        Ok(AudioSidechainConfig::default()
            .with_key_bus(self.typed(KEY_BUS).to_string())
            .with_threshold_db(self.number(THRESHOLD, "threshold in dB", defaults.threshold_db)?)
            .with_ratio(self.number(RATIO, "ratio", defaults.ratio)?)
            .with_attack_seconds(self.number(ATTACK, "time in seconds", defaults.attack_seconds)?)
            .with_release_seconds(self.number(RELEASE, "time in seconds", defaults.release_seconds)?))
    }

    /// What the button `id` would write to the settings text.
    fn plan(&self, text: &str, id: &str) -> Result<Plan, String> {
        let bus = self.typed(BUS);
        let vca = self.typed(VCA_NAME);
        Ok(match id {
            SET_PARENT => (
                format!("Route bus {bus}"),
                plan_set_parent(text, bus, self.typed(PARENT)).map_err(|error| error.to_string())?,
            ),
            SET_VCA => (
                format!("Set VCA of bus {bus}"),
                plan_set_vca_member(text, bus, self.typed(VCA)).map_err(|error| error.to_string())?,
            ),
            ADD_SEND => (
                "Add send".to_string(),
                plan_add_send(text, &self.send()?).map_err(|error| error.to_string())?,
            ),
            SET_SEND => (
                "Edit send".to_string(),
                plan_set_send(text, self.send_index()?, &self.send()?).map_err(|error| error.to_string())?,
            ),
            REMOVE_SEND => (
                "Remove send".to_string(),
                plan_remove_send(text, self.send_index()?).map_err(|error| error.to_string())?,
            ),
            SET_SIDECHAIN => (
                format!("Set sidechain of bus {bus}"),
                plan_set_sidechain(text, bus, &self.sidechain()?).map_err(|error| error.to_string())?,
            ),
            CLEAR_SIDECHAIN => (
                format!("Clear sidechain of bus {bus}"),
                plan_clear_sidechain(text, bus).map_err(|error| error.to_string())?,
            ),
            ADD_VCA => (
                format!("Add VCA {vca}"),
                plan_add_vca(text, vca, self.number(VCA_VOLUME, "volume in dB", 0.0)?)
                    .map_err(|error| error.to_string())?,
            ),
            REMOVE_VCA => (
                format!("Remove VCA {vca}"),
                plan_remove_vca(text, vca).map_err(|error| error.to_string())?,
            ),
            REMOVE => (
                format!("Remove bus {bus}"),
                plan_remove_bus(text, &project_buses().map_err(|error| error.to_string())?, bus)
                    .map_err(|error| error.to_string())?,
            ),
            _ => return Err(format!("{id} is not a routing command.")),
        })
    }

    /// The verdict on the command the input `id` feeds, before any button is
    /// pressed.
    fn check_of(&self, text: &str, id: &str) -> String {
        let command = match id {
            BUS | PARENT => SET_PARENT,
            VCA => SET_VCA,
            SEND_INDEX | SEND_SOURCE | SEND_TARGET | SEND_LEVEL | SEND_TAP => {
                if self.typed(SEND_INDEX).is_empty() {
                    ADD_SEND
                } else {
                    SET_SEND
                }
            }
            KEY_BUS | THRESHOLD | RATIO | ATTACK | RELEASE => SET_SIDECHAIN,
            VCA_NAME | VCA_VOLUME => ADD_VCA,
            _ => return String::new(),
        };
        match self.plan(text, command) {
            Ok((label, _)) => format!("{label}: valid."),
            Err(message) => message,
        }
    }

    fn command(&mut self, document: &mut DocumentSession, id: &str) -> Result<(), String> {
        if id == SHOW_REMOVAL {
            self.removal = self.show_removal(document.text())?;
            return Ok(());
        }
        let (label, edits) = self.plan(document.text(), id)?;
        if id == REMOVE {
            self.removal.clear();
        }
        document
            .edit_fields(&label, &edits)
            .map_err(|error| error.to_string())?;
        Ok(())
    }

    fn show_removal(&self, text: &str) -> Result<String, String> {
        let bus = self.typed(BUS);
        let buses = project_buses().map_err(|error| error.to_string())?;
        let lines = removal_consequences(text, &buses, bus, &bus_uses(bus)?).map_err(|error| error.to_string())?;
        Ok(lines.join("\n"))
    }
}

/// The events and snapshots of the project that name `bus`.
fn bus_uses(bus: &str) -> Result<Vec<BusUse>, String> {
    let mut uses = Vec::new();
    for asset in host::assets_under("assets").map_err(|error| error.to_string())? {
        if !asset.path.ends_with(".acaciadata") {
            continue;
        }
        let Ok(document) = DocumentSession::open_asset(&asset.id, &asset.path) else {
            continue;
        };
        let what = match document.data_type() {
            EVENT_DATA_TYPE => document
                .read::<AudioEventDefinition>()
                .is_ok_and(|event| event.bus == bus)
                .then_some("plays on it"),
            SNAPSHOT_DATA_TYPE => document
                .read::<AudioSnapshot>()
                .is_ok_and(|snapshot| snapshot.bus_volumes.iter().any(|(name, _)| name == bus))
                .then_some("sets its volume"),
            _ => None,
        };
        if let Some(what) = what {
            uses.push(BusUse { path: asset.path, what });
        }
    }
    Ok(uses)
}

#[cfg(test)]
#[path = "../tests/mixer/routing_panel.rs"]
mod tests;
