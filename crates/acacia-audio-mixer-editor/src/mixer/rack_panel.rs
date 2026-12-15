//! The rack page: a bus's chain as the file holds it, and any chain as the game
//! plays it. The window's update reads the game, and only while the page shows.

use acacia_audio_mixer::event::automation::MASTER_BUS;
use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor_rs::ui::presentation::UIActionEvent;
use acacia_editor_rs::{EditorGui, EditorWindow};

use acacia_audio_session_editor::audio_panel;
use acacia_audio_session_editor::document::{
    AudioPanel, DocumentSession, FieldEdit, FormAudioPanel, FormInputs, PanelError, PanelHost, form_action,
};

use super::console::{LiveMix, MixSource};
use super::console_panel::injected_source;
use super::live_rack::{LiveRack, LiveTarget, live_chain_text, processors_text};
use acacia_audio_session_editor::catalog::MIXER_DATA_TYPE;

use super::rack::{
    bus_chain, descriptors_text, effect_kind, kinds_text, plan_add_effect, plan_move_effect, plan_remove_effect,
    plan_set_parameter,
};

const CHAIN: &str = "mixer-rack-chain";
const DESCRIPTORS: &str = "mixer-rack-descriptors";
const KINDS: &str = "mixer-rack-kinds";
const LIVE_CHAIN: &str = "mixer-rack-live-chain";
const LIVE_STATUS: &str = "mixer-rack-live-status";
const PROCESSORS: &str = "mixer-rack-processors";

const BUS: &str = "mixer-rack-bus";
const INDEX: &str = "mixer-rack-index";
const KIND: &str = "mixer-rack-kind";
const IMPULSE: &str = "mixer-rack-impulse";
const TO: &str = "mixer-rack-to";
const PARAMETER: &str = "mixer-rack-parameter";
const VALUE: &str = "mixer-rack-value";
const LIVE_TARGET: &str = "mixer-rack-live-target";
const LIVE_INDEX: &str = "mixer-rack-live-index";
const LIVE_TO: &str = "mixer-rack-live-to";
const LIVE_PARAMETER: &str = "mixer-rack-live-parameter";
const LIVE_VALUE: &str = "mixer-rack-live-value";
const LIVE_KIND: &str = "mixer-rack-live-kind";

const ADD: &str = "mixer-rack-add";
const REMOVE: &str = "mixer-rack-remove";
const MOVE: &str = "mixer-rack-move";
const SET: &str = "mixer-rack-set";
const LIVE_SELECT: &str = "mixer-rack-live-select";
const LIVE_BYPASS: &str = "mixer-rack-live-bypass";
const LIVE_ENABLE: &str = "mixer-rack-live-enable";
const LIVE_MOVE: &str = "mixer-rack-live-move";
const LIVE_REMOVE: &str = "mixer-rack-live-remove";
const LIVE_SET: &str = "mixer-rack-live-set";
const LIVE_ADD: &str = "mixer-rack-live-add";

const NO_GAME: &str = "No game is playing. The chains here read a playing game.";

acacia_editor_rs::package_asset!("mixer/rack.html");

audio_panel! {
    id: "acacia-audio.mixer.rack",
    title: "Effects",
    data_type: MIXER_DATA_TYPE,
    document: "package://acacia-audio/mixer/rack.html",
    landmark: CHAIN,
    order: 4,
    actions: &[
        BUS, INDEX, KIND, IMPULSE, TO, PARAMETER, VALUE, LIVE_TARGET, LIVE_INDEX, LIVE_TO,
        LIVE_PARAMETER, LIVE_VALUE, LIVE_KIND, ADD, REMOVE, MOVE, SET, LIVE_SELECT, LIVE_BYPASS,
        LIVE_ENABLE, LIVE_MOVE, LIVE_REMOVE, LIVE_SET, LIVE_ADD,
    ],
    make: || Box::<RackPanel>::default(),
}

/// What outlives any one panel: the window's update still reaches this.
#[derive(Default)]
struct RackBench {
    link: Option<Rc<dyn MixSource>>,
    rack: LiveRack,
    target: String,
    live: String,
    processors: String,
    status: String,
}

thread_local! {
    static BENCH: RefCell<RackBench> = RefCell::default();
}

type Lines = [(&'static str, Option<String>); 3];

fn changed(shown: &mut String, text: String) -> Option<String> {
    (*shown != text).then(|| {
        shown.clone_from(&text);
        text
    })
}

impl RackBench {
    fn source(&mut self) -> Result<Rc<dyn MixSource>, String> {
        if let Some(source) = injected_source().or_else(|| self.link.clone()) {
            return Ok(source);
        }
        let link: Rc<dyn MixSource> = Rc::new(LiveMix::shared().map_err(|error| error.to_string())?);
        self.link = Some(link.clone());
        Ok(link)
    }

    /// Off show: hold nothing of the game.
    fn rest(&mut self) {
        self.link = None;
        self.rack = LiveRack::default();
        self.live.clear();
        self.processors.clear();
        self.status.clear();
    }

    fn refresh(&mut self) -> Result<Lines, String> {
        let source = self.source()?;
        source.update();
        let (live, processors) = match source.observation() {
            None => (NO_GAME.to_string(), processors_text(None)),
            Some(seen) => {
                let live = LiveTarget::parse(&self.target)
                    .and_then(|target| {
                        let chain = target.chain(&seen.snapshot)?;
                        Ok(live_chain_text(chain, self.rack.selected()))
                    })
                    .unwrap_or_else(|problem| problem.to_string());
                (live, processors_text(seen.snapshot.processors.as_ref()))
            }
        };
        let status = source.refusal().unwrap_or_default();
        Ok([
            (LIVE_CHAIN, changed(&mut self.live, live)),
            (PROCESSORS, changed(&mut self.processors, processors)),
            (LIVE_STATUS, changed(&mut self.status, status)),
        ])
    }
}

/// The window has gone out of view, where its update stops too.
pub(super) fn out_of_view() {
    BENCH.with_borrow_mut(RackBench::rest);
}

/// Read the game for the page, when the page is what shows. Call from the
/// window's `on_update`.
pub(super) fn update<T: EditorWindow>(gui: &EditorGui<T>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let presentation = gui.presentation()?;
    let shown = match &presentation {
        Some(presentation) => presentation.find_element(LIVE_CHAIN)?.is_some(),
        None => false,
    };
    if !shown {
        BENCH.with_borrow_mut(RackBench::rest);
        return Ok(());
    }
    let lines = BENCH.with_borrow_mut(RackBench::refresh)?;
    let Some(presentation) = presentation else {
        return Ok(());
    };
    for (id, text) in lines {
        let (Some(text), Some(element)) = (text, presentation.find_element(id)?) else {
            continue;
        };
        presentation.set_text(element, &text)?;
    }
    Ok(())
}

#[derive(Default)]
struct RackPanel {
    inputs: FormInputs,
}

impl RackPanel {
    fn typed(&self, id: &str) -> &str {
        self.inputs.typed(id)
    }

    fn bus(&self) -> &str {
        match self.typed(BUS) {
            "" => MASTER_BUS,
            bus => bus,
        }
    }

    fn position(&self, id: &str, what: &str) -> Result<usize, String> {
        self.inputs.parse_usize(id, what).map_err(|error| error.to_string())
    }

    fn number(&self, id: &str) -> Result<f64, String> {
        self.inputs
            .parse_f64_as(id, "a value")
            .map_err(|error| error.to_string())
    }

    /// The controls of the effect typed, or else of the kind typed.
    fn descriptors(&self, text: &str) -> String {
        let of_index = bus_chain(text, self.bus()).ok().and_then(|chain| {
            let effect = chain.effects.get(self.typed(INDEX).parse::<usize>().ok()?)?;
            effect_kind(effect.get("type")?.as_str()?).ok()
        });
        of_index
            .or_else(|| effect_kind(self.typed(KIND)).ok())
            .map(descriptors_text)
            .unwrap_or_default()
    }

    fn authored(&self, text: &str, id: &str) -> Result<(String, Vec<FieldEdit>), String> {
        let bus = self.bus();
        Ok(match id {
            ADD => {
                let kind = self.typed(KIND);
                (
                    format!("Add {kind} to {bus}"),
                    plan_add_effect(text, bus, kind, self.typed(IMPULSE)).map_err(|error| error.to_string())?,
                )
            }
            REMOVE => {
                let index = self.position(INDEX, "effect position")?;
                (
                    format!("Remove effect {index} of {bus}"),
                    plan_remove_effect(text, bus, index).map_err(|error| error.to_string())?,
                )
            }
            MOVE => {
                let index = self.position(INDEX, "effect position")?;
                let to = self.position(TO, "position to move to")?;
                (
                    format!("Move effect {index} of {bus}"),
                    plan_move_effect(text, bus, index, to).map_err(|error| error.to_string())?,
                )
            }
            SET => {
                let index = self.position(INDEX, "effect position")?;
                let name = self.typed(PARAMETER);
                (
                    format!("Set {name} of effect {index} of {bus}"),
                    plan_set_parameter(text, bus, index, name, self.number(VALUE)?)
                        .map_err(|error| error.to_string())?,
                )
            }
            _ => return Err(format!("{id} is not a rack command.")),
        })
    }

    fn live(&self, id: &str) -> Result<(), String> {
        BENCH.with_borrow_mut(|bench| {
            let source = bench.source()?;
            source.update();
            let target = LiveTarget::parse(self.typed(LIVE_TARGET)).map_err(|error| error.to_string())?;
            let seen = source.observation().ok_or_else(|| NO_GAME.to_string())?;
            let mix = &seen.snapshot;
            match id {
                LIVE_SELECT => bench
                    .rack
                    .select(mix, &target, self.position(LIVE_INDEX, "effect position")?)
                    .map_err(|error| error.to_string()),
                LIVE_BYPASS => bench.rack.set_bypass(&*source, true).map_err(|error| error.to_string()),
                LIVE_ENABLE => bench
                    .rack
                    .set_bypass(&*source, false)
                    .map_err(|error| error.to_string()),
                LIVE_MOVE => bench
                    .rack
                    .move_to(&*source, self.position(LIVE_TO, "position to move to")?)
                    .map_err(|error| error.to_string()),
                LIVE_REMOVE => bench.rack.remove(&*source).map_err(|error| error.to_string()),
                LIVE_SET => bench
                    .rack
                    .set_parameter(&*source, mix, self.typed(LIVE_PARAMETER), self.number(LIVE_VALUE)?)
                    .map_err(|error| error.to_string()),
                LIVE_ADD => {
                    LiveRack::add(&*source, mix, &target, self.typed(LIVE_KIND)).map_err(|error| error.to_string())
                }
                _ => Err(format!("{id} is not a rack command.")),
            }
        })
    }

    fn command(&self, document: &mut DocumentSession, id: &str) -> Result<(), String> {
        if matches!(id, ADD | REMOVE | MOVE | SET) {
            let (label, edits) = self.authored(document.text(), id)?;
            document
                .edit_fields(&label, &edits)
                .map_err(|error| error.to_string())?;
            return Ok(());
        }
        self.live(id)
    }
}

impl AudioPanel for RackPanel {
    fn present(&mut self, host: &mut PanelHost<'_>) -> Result<(), PanelError> {
        let text = host.document.text().to_string();
        let chain = bus_chain(&text, self.bus())
            .map(|chain| chain.text())
            .unwrap_or_else(|problem| problem.to_string());
        host.set_text(CHAIN, &chain)?;
        host.set_text(DESCRIPTORS, &self.descriptors(&text))?;
        host.set_text(KINDS, &kinds_text())
    }

    fn action(&mut self, host: &mut PanelHost<'_>, action: UIActionEvent<'_>) -> Result<(), PanelError> {
        form_action(self, host, action)
    }
}

impl FormAudioPanel for RackPanel {
    fn form_input(&mut self, _host: &mut PanelHost<'_>, id: &str, value: String) -> Result<bool, PanelError> {
        if id == LIVE_TARGET {
            BENCH.with_borrow_mut(|bench| bench.target.clone_from(&value));
        }
        self.inputs.insert(id.to_owned(), value);
        Ok(true)
    }

    fn form_command(&mut self, host: &mut PanelHost<'_>, id: &str) -> Result<(), PanelError> {
        self.command(host.document, id).map_err(PanelError::InvalidInput)
    }
}

#[cfg(test)]
#[path = "../tests/mixer/rack_panel.rs"]
mod tests;
