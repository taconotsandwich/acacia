//! The chain an event gives its voices, beside what the game has registered.

use std::collections::HashMap;

use acacia_audio::AudioProcessorsInspection;
use acacia_editor_rs::UiAction;
use acacia_editor_rs::ui::{UiEventId, UiEventPhase};

use crate::document::{
    AudioPanel, Diagnostic, DocumentSession, PanelHost, action_text, audio_panel,
};
use crate::event::EVENT_DATA_TYPE;

use super::console::{LiveMix, MixSource};
use super::console_panel::injected_source;
use super::rack::{descriptors_text, effect_kind};
use super::voice_rack::{
    voice_add_builtin, voice_add_registered, voice_chain_text, voice_move, voice_remove,
    voice_set_bypass, voice_set_parameter,
};

const CHAIN: &str = "mixer-voice-rack-chain";
const DESCRIPTORS: &str = "mixer-voice-rack-descriptors";

const KIND: &str = "mixer-voice-rack-kind";
const IMPULSE: &str = "mixer-voice-rack-impulse";
const PROCESSOR: &str = "mixer-voice-rack-processor";
const INDEX: &str = "mixer-voice-rack-index";
const TO: &str = "mixer-voice-rack-to";
const PARAMETER: &str = "mixer-voice-rack-parameter";
const VALUE: &str = "mixer-voice-rack-value";

const ADD: &str = "mixer-voice-rack-add";
const ADD_REGISTERED: &str = "mixer-voice-rack-add-registered";
const REMOVE: &str = "mixer-voice-rack-remove";
const MOVE: &str = "mixer-voice-rack-move";
const BYPASS: &str = "mixer-voice-rack-bypass";
const ENABLE: &str = "mixer-voice-rack-enable";
const SET: &str = "mixer-voice-rack-set";
const CHECK: &str = "mixer-voice-rack-check";

acacia_editor_rs::package_asset!("mixer/voice_rack.html");

audio_panel! {
    id: "acacia-audio.mixer.voice-rack",
    title: "Voice Effects",
    data_type: EVENT_DATA_TYPE,
    document: "package://acacia-audio/mixer/voice_rack.html",
    landmark: CHAIN,
    // After the source panel, which the window reaches from its first panel.
    order: 1001,
    actions: &[
        KIND, IMPULSE, PROCESSOR, INDEX, TO, PARAMETER, VALUE, ADD, ADD_REGISTERED, REMOVE, MOVE,
        BYPASS, ENABLE, SET, CHECK,
    ],
    make: || Box::<VoiceRackPanel>::default(),
}

/// What the game has registered, read once: this window has no update to keep
/// reading it from. None when no game answered.
fn registered() -> Option<AudioProcessorsInspection> {
    let source: std::rc::Rc<dyn MixSource> = match injected_source() {
        Some(source) => source,
        None => std::rc::Rc::new(LiveMix::shared().ok()?),
    };
    source.update();
    source.observation()?.snapshot.processors.clone()
}

#[derive(Default)]
struct VoiceRackPanel {
    typed: HashMap<String, String>,
}

impl VoiceRackPanel {
    fn typed(&self, id: &str) -> &str {
        self.typed.get(id).map_or("", |value| value.trim())
    }

    fn position(&self, id: &str, what: &str) -> Result<usize, String> {
        let value = self.typed(id);
        value
            .parse()
            .map_err(|_| format!("'{value}' is not a {what}."))
    }

    fn number(&self, id: &str) -> Result<f64, String> {
        let value = self.typed(id);
        value
            .parse()
            .ok()
            .filter(|number: &f64| number.is_finite())
            .ok_or_else(|| format!("'{value}' is not a value."))
    }

    /// The labelled text a command leaves the document with.
    fn plan(&self, text: &str, id: &str) -> Result<(String, String), String> {
        let index = || self.position(INDEX, "effect position");
        Ok(match id {
            ADD => {
                let kind = self.typed(KIND);
                (
                    format!("Add {kind} to the voice chain"),
                    voice_add_builtin(text, kind, self.typed(IMPULSE))?,
                )
            }
            ADD_REGISTERED => {
                let processor = self.typed(PROCESSOR);
                (
                    format!("Add {processor} to the voice chain"),
                    voice_add_registered(text, processor)?,
                )
            }
            REMOVE => (
                "Remove a voice effect".to_string(),
                voice_remove(text, index()?)?,
            ),
            MOVE => (
                "Move a voice effect".to_string(),
                voice_move(text, index()?, self.position(TO, "position to move to")?)?,
            ),
            BYPASS => (
                "Bypass a voice effect".to_string(),
                voice_set_bypass(text, index()?, true)?,
            ),
            ENABLE => (
                "Enable a voice effect".to_string(),
                voice_set_bypass(text, index()?, false)?,
            ),
            SET => {
                let name = self.typed(PARAMETER);
                (
                    format!("Set {name} of a voice effect"),
                    voice_set_parameter(
                        text,
                        index()?,
                        name,
                        self.number(VALUE)?,
                        registered().as_ref(),
                    )?,
                )
            }
            _ => return Err(format!("{id} is not a voice rack command.")),
        })
    }

    fn command(&self, document: &mut DocumentSession, id: &str) -> Result<(), String> {
        if id == CHECK {
            return Ok(());
        }
        let (label, text) = self.plan(document.text(), id)?;
        document.set_text(text);
        document.save(&label)?;
        Ok(())
    }
}

impl AudioPanel for VoiceRackPanel {
    fn present(&mut self, host: &mut PanelHost<'_>) -> Result<(), String> {
        let chain = voice_chain_text(host.document.text(), registered().as_ref())
            .unwrap_or_else(|problem| problem);
        host.set_text(CHAIN, &chain)?;
        let descriptors = effect_kind(self.typed(KIND))
            .map(descriptors_text)
            .unwrap_or_default();
        host.set_text(DESCRIPTORS, &descriptors)
    }

    fn action(&mut self, host: &mut PanelHost<'_>, action: UiAction<'_>) -> Result<(), String> {
        let id = action.authored_id()?.to_string();
        if let Some(value) = action_text(&action)? {
            self.typed.insert(id, value);
            return self.present(host);
        }
        if action.event.what() != (UiEventId::Click, UiEventPhase::End) {
            return Ok(());
        }
        host.document.clear_diagnostics();
        if let Err(message) = self.command(host.document, &id) {
            host.document.report(Diagnostic::error(None, message));
        }
        self.present(host)
    }
}
