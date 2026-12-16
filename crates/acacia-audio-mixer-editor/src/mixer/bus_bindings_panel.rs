//! The bus bindings page: which global parameters drive which buses, which bus
//! levels feed which parameters, and what the game makes of the table.

use std::rc::Rc;

use acacia_audio::{AudioEvent, AudioEventParameterInfo, Automation};
use acacia_editor_rs::ui::presentation::UIActionEvent;

use acacia_audio_session_editor::audio_panel;
use acacia_audio_session_editor::catalog::EVENT_DATA_TYPE;
use acacia_audio_session_editor::document::host;
use acacia_audio_session_editor::document::{
    AudioPanel, DocumentSession, FormAudioPanel, FormInputs, PanelError, PanelHost, form_action,
};

use super::bus_bindings::{
    continuous_parameter, parse_points, parse_shape, parse_target, plan_remove_binding, plan_remove_binding_parameter,
    plan_remove_meter, plan_set_binding, plan_set_binding_parameter, plan_set_meter,
};
use super::bus_bindings_view::{binding_problems, bindings_text, global_conflicts, live_bindings_text, send_bindings};
use super::console::MixSource;
use super::console_panel::page_source;
use super::hdr::NO_GAME;
use acacia_audio_session_editor::catalog::MIXER_DATA_TYPE;
use acacia_audio_session_editor::catalog::load_mixer;

const TABLE: &str = "mixer-bindings-table";
const PROBLEMS: &str = "mixer-bindings-problems";
const LIVE: &str = "mixer-bindings-live";

const NAME: &str = "mixer-bindings-name";
const SCOPE: &str = "mixer-bindings-scope";
const MIN: &str = "mixer-bindings-min";
const MAX: &str = "mixer-bindings-max";
const DEFAULT: &str = "mixer-bindings-default";
const SET_PARAMETER: &str = "mixer-bindings-set-parameter";
const REMOVE_PARAMETER: &str = "mixer-bindings-remove-parameter";

const PARAMETER: &str = "mixer-bindings-parameter";
const KIND: &str = "mixer-bindings-kind";
const BUS: &str = "mixer-bindings-bus";
const TARGET_BUS: &str = "mixer-bindings-target-bus";
const SLOT: &str = "mixer-bindings-slot";
const INDEX: &str = "mixer-bindings-index";
const POINTS: &str = "mixer-bindings-points";
const SHAPE: &str = "mixer-bindings-shape";
const SET_BINDING: &str = "mixer-bindings-set-binding";

const METER_BUS: &str = "mixer-bindings-meter-bus";
const METER_PARAMETER: &str = "mixer-bindings-meter-parameter";
const ATTACK: &str = "mixer-bindings-attack";
const RELEASE: &str = "mixer-bindings-release";
const SET_METER: &str = "mixer-bindings-set-meter";

const ENTRY: &str = "mixer-bindings-entry";
const REMOVE_BINDING: &str = "mixer-bindings-remove-binding";
const REMOVE_METER: &str = "mixer-bindings-remove-meter";
const SEND: &str = "mixer-bindings-send";
const CHECK: &str = "mixer-bindings-check";

acacia_editor_rs::package_asset!("mixer/bus_bindings.html");

audio_panel! {
    id: "acacia-audio.mixer.bus-bindings",
    title: "Bus Bindings",
    data_type: MIXER_DATA_TYPE,
    document: "package://acacia-audio/mixer/bus_bindings.html",
    landmark: TABLE,
    order: 6,
    actions: &[
        NAME, SCOPE, MIN, MAX, DEFAULT, SET_PARAMETER, REMOVE_PARAMETER, PARAMETER, KIND, BUS,
        TARGET_BUS, SLOT, INDEX, POINTS, SHAPE, SET_BINDING, METER_BUS, METER_PARAMETER, ATTACK,
        RELEASE, SET_METER, ENTRY, REMOVE_BINDING, REMOVE_METER, SEND, CHECK,
    ],
    make: || Box::<BindingsPanel>::default(),
}

/// The global parameters the project's events declare, each with its place.
fn project_globals() -> Result<Vec<(String, AudioEventParameterInfo)>, String> {
    let mut globals = Vec::new();
    for asset in host::assets_under("assets").map_err(|error| error.to_string())? {
        if !asset.path.ends_with(".acaciadata") {
            continue;
        }
        let Ok(document) = DocumentSession::open_asset(&asset.id, &asset.path) else {
            continue;
        };
        if document.data_type() != EVENT_DATA_TYPE {
            continue;
        }
        let Ok(event) = document.read::<AudioEvent>() else {
            continue;
        };
        globals.extend(
            event
                .parameters
                .into_iter()
                .map(|parameter| (asset.path.clone(), parameter)),
        );
    }
    Ok(globals)
}

#[derive(Default)]
struct BindingsPanel {
    inputs: FormInputs,
    live: String,
    source: Option<Rc<dyn MixSource>>,
}

impl BindingsPanel {
    fn typed(&self, id: &str) -> &str {
        self.inputs.typed(id)
    }

    fn number(&self, id: &str, blank: Option<f32>) -> Result<f32, String> {
        self.inputs.parse_f32(id, blank).map_err(|error| error.to_string())
    }

    fn entry(&self) -> Result<usize, String> {
        self.inputs
            .parse_usize(ENTRY, "row of the table")
            .map_err(|error| error.to_string())
    }

    fn set_parameter(&self, document: &mut DocumentSession) -> Result<(), String> {
        let min = self.number(MIN, Some(0.0))?;
        let max = self.number(MAX, Some(1.0))?;
        let default = self.number(DEFAULT, Some(min))?;
        let name = self.typed(NAME);
        let parameter =
            continuous_parameter(name, self.typed(SCOPE), min, max, default).map_err(|error| error.to_string())?;
        let conflicts = global_conflicts(std::slice::from_ref(&parameter), &project_globals()?);
        if let Some(conflict) = conflicts.into_iter().next() {
            return Err(conflict);
        }
        let edits = plan_set_binding_parameter(document.text(), &parameter).map_err(|error| error.to_string())?;
        document
            .edit_fields(&format!("Set bus parameter {name}"), &edits)
            .map_err(|error| error.to_string())?;
        Ok(())
    }

    fn binding(&self) -> Result<Automation, String> {
        let target = parse_target(
            self.typed(KIND),
            self.typed(BUS),
            self.typed(TARGET_BUS),
            self.typed(SLOT),
            self.typed(INDEX),
        )
        .map_err(|error| error.to_string())?;
        let points = parse_points(self.typed(POINTS)).map_err(|error| error.to_string())?;
        let mut binding = Automation::new(self.typed(PARAMETER), target, points).map_err(|error| error.to_string())?;
        binding.shape = parse_shape(self.typed(SHAPE)).map_err(|error| error.to_string())?;
        Ok(binding)
    }

    fn set_meter(&self, document: &mut DocumentSession) -> Result<(), String> {
        let bus = self.typed(METER_BUS);
        let defaults = acacia_audio::EnvelopeOptions::default();
        let edits = plan_set_meter(
            document.text(),
            bus,
            self.typed(METER_PARAMETER),
            self.number(ATTACK, Some(defaults.attack_ms))?,
            self.number(RELEASE, Some(defaults.release_ms))?,
        )
        .map_err(|error| error.to_string())?;
        document
            .edit_fields(&format!("Set the meter on {bus}"), &edits)
            .map_err(|error| error.to_string())?;
        Ok(())
    }

    /// Read the game, and what the project's events say of the file's table.
    fn check(&mut self, document: &DocumentSession) -> Result<(), String> {
        let source = page_source(&mut self.source)?;
        source.update();
        self.live = source
            .observation()
            .map_or(NO_GAME.to_string(), |seen| live_bindings_text(&seen.snapshot));
        if let Some(refusal) = source.refusal() {
            return Err(refusal);
        }
        let declared = load_mixer(document.text())
            .map_err(|error| error.to_string())?
            .bus_bindings
            .parameters;
        match global_conflicts(&declared, &project_globals()?).first() {
            Some(conflict) => Err(conflict.clone()),
            None => Ok(()),
        }
    }

    fn command(&mut self, document: &mut DocumentSession, id: &str) -> Result<(), String> {
        match id {
            SET_PARAMETER => self.set_parameter(document)?,
            REMOVE_PARAMETER => {
                let name = self.typed(NAME);
                let edits = plan_remove_binding_parameter(document.text(), name).map_err(|error| error.to_string())?;
                document
                    .edit_fields(&format!("Remove bus parameter {name}"), &edits)
                    .map_err(|error| error.to_string())?;
            }
            SET_BINDING => {
                let edits = plan_set_binding(document.text(), &self.binding()?).map_err(|error| error.to_string())?;
                document
                    .edit_fields("Set a bus binding", &edits)
                    .map_err(|error| error.to_string())?;
            }
            REMOVE_BINDING => {
                let edits = plan_remove_binding(document.text(), self.entry()?).map_err(|error| error.to_string())?;
                document
                    .edit_fields("Remove a bus binding", &edits)
                    .map_err(|error| error.to_string())?;
            }
            SET_METER => self.set_meter(document)?,
            REMOVE_METER => {
                let edits = plan_remove_meter(document.text(), self.entry()?).map_err(|error| error.to_string())?;
                document
                    .edit_fields("Remove a bus meter", &edits)
                    .map_err(|error| error.to_string())?;
            }
            SEND => {
                let source = page_source(&mut self.source)?;
                send_bindings(&*source, document.text()).map_err(|error| error.to_string())?;
                self.live = "Sent the table to the game.".to_string();
            }
            CHECK => self.check(document)?,
            _ => {}
        }
        Ok(())
    }
}

impl AudioPanel for BindingsPanel {
    fn present(&mut self, host: &mut PanelHost<'_>) -> Result<(), PanelError> {
        let text = host.document.text().to_string();
        host.set_text(TABLE, &bindings_text(&text))?;
        host.set_text(PROBLEMS, &binding_problems(&text).join("\n"))?;
        host.set_text(LIVE, &self.live)
    }

    fn action(&mut self, host: &mut PanelHost<'_>, action: UIActionEvent<'_>) -> Result<(), PanelError> {
        form_action(self, host, action)
    }
}

impl FormAudioPanel for BindingsPanel {
    fn form_input(&mut self, _host: &mut PanelHost<'_>, id: &str, value: String) -> Result<bool, PanelError> {
        self.inputs.insert(id.to_owned(), value);
        Ok(false)
    }

    fn form_command(&mut self, host: &mut PanelHost<'_>, id: &str) -> Result<(), PanelError> {
        self.command(host.document, id).map_err(PanelError::InvalidInput)
    }
}

#[cfg(test)]
#[path = "../tests/mixer/bus_bindings_panel.rs"]
mod tests;
