//! A music switch's transition matrix: what selects the music, which event each
//! label plays, and how the music moves between them. For a chosen pair of labels
//! the panel asks the runtime which rule it would follow, and says why.
//!
//! A new table often needs more than one field to hold together, such as a new
//! parameter and the cases that answer it. So an edit the runtime would refuse
//! writes nothing and waits with its text, and the next edit tries them together.

pub(super) mod order;
pub(super) mod rows;

use std::collections::BTreeMap;

use acacia_audio::{AudioEventDefinition, Instrument, ParameterKind};
use acacia_audio_event_model::{
    Timeline, child_options::ChildOptions, music_switch::MusicSwitchContainer,
    stinger::StingerTable,
};
use acacia_editor_rs::UiAction;
use acacia_editor_rs::ui::{UiEventId, UiEventPhase};

use crate::event::{
    cases_text, inherits_text, instrument_kind, labels_of, overrides_text, parse_cases,
    parse_overrides, rename_label,
};
use acacia_audio_session_editor::audio_panel;
use acacia_audio_session_editor::catalog::EVENT_DATA_TYPE;
use acacia_audio_session_editor::document::{AudioPanel, Diagnostic, PanelHost, action_text};

use super::fields::{edit_event, error, holds_voices, refusal, show_part};

use order::answer;
use rows::{parse_rules, rules_text};

pub(super) const PARAMETER: &str = "matrix-parameter";
pub(super) const CASES: &str = "matrix-cases";
pub(super) const DEFAULT: &str = "matrix-default";
pub(super) const RULES: &str = "matrix-rules";
pub(super) const CHILD_PARAMETERS: &str = "matrix-child-parameters";
pub(super) const CHILD_INHERIT_PARAMETERS: &str = "matrix-child-inherit-parameters";
pub(super) const CHILD_INHERIT_BUS: &str = "matrix-child-inherit-bus";
const RENAME_FROM: &str = "matrix-rename-from";
const RENAME_TO: &str = "matrix-rename-to";
const RENAME: &str = "matrix-rename";
const FROM: &str = "matrix-from";
const TO: &str = "matrix-to";
const ANSWER: &str = "matrix-answer";
const MAKE: &str = "matrix-make";
const NOTE: &str = "matrix-note";
const FIELDS: &str = "matrix-part-fields";
const UNCASED: &str = "matrix-uncased";
const INHERITS: &str = "matrix-child-inherits";

acacia_editor_rs::package_asset!("music/matrix.html");

audio_panel! {
    id: "acacia-audio.music.matrix",
    title: "Transition Matrix",
    data_type: EVENT_DATA_TYPE,
    document: "package://acacia-audio/music/matrix.html",
    landmark: RULES,
    order: 90,
    actions: &[
        PARAMETER, CASES, DEFAULT, RULES, CHILD_PARAMETERS, CHILD_INHERIT_PARAMETERS,
        CHILD_INHERIT_BUS, RENAME_FROM, RENAME_TO, RENAME, FROM, TO, MAKE,
    ],
    make: || Box::new(MatrixPanel::default()),
}

/// Text typed into a field and not written yet, by field.
pub(super) type Pending = BTreeMap<String, String>;

fn not_a_music_switch() -> Diagnostic {
    error(
        "instrument",
        "This event's instrument is not a music switch.",
    )
}

/// The text of a field.
pub(super) fn apply_text(
    event: &mut AudioEventDefinition,
    id: &str,
    text: &str,
) -> Result<(), Diagnostic> {
    let Instrument::MusicSwitch(switch) = &mut event.instrument else {
        return Err(not_a_music_switch());
    };
    match id {
        PARAMETER => text.trim().clone_into(&mut switch.parameter),
        CASES => switch.cases = parse_cases(text)?,
        DEFAULT => {
            switch.default_event = Some(text.trim())
                .filter(|reference| !reference.is_empty())
                .map(str::to_owned);
        }
        RULES => switch.rules = parse_rules(text)?,
        CHILD_PARAMETERS => {
            switch.child.parameters = parse_overrides("child.parameters", text)?;
        }
        _ => {}
    }
    Ok(())
}

/// The press of a toggle.
pub(super) fn apply_click(event: &mut AudioEventDefinition, id: &str) -> Result<(), Diagnostic> {
    let Instrument::MusicSwitch(switch) = &mut event.instrument else {
        return Err(not_a_music_switch());
    };
    match id {
        CHILD_INHERIT_PARAMETERS => {
            switch.child.inherit_parameters = !switch.child.inherit_parameters;
        }
        CHILD_INHERIT_BUS => switch.child.inherit_bus = !switch.child.inherit_bus,
        _ => {}
    }
    Ok(())
}

/// All an edit writes: the texts still waiting, then `edit`. What the runtime
/// would refuse comes back as its reason, and the caller writes nothing.
pub(super) fn apply_edits(
    event: &mut AudioEventDefinition,
    pending: &Pending,
    edit: impl FnOnce(&mut AudioEventDefinition) -> Result<(), Diagnostic>,
) -> Result<(), Diagnostic> {
    for (id, text) in pending {
        apply_text(event, id, text)?;
    }
    edit(event)?;
    event
        .validate()
        .map_err(|reason| error("instrument", reason.to_string()))
}

/// The instruments the instrument panel would replace, on an event holding
/// nothing a voiceless instrument refuses.
fn may_make(event: &AudioEventDefinition) -> Result<(), Diagnostic> {
    let replaceable = holds_voices(&event.instrument)
        || matches!(
            event.instrument,
            Instrument::Nested { .. }
                | Instrument::Command { .. }
                | Instrument::Snapshot { .. }
                | Instrument::Switch(_)
        );
    if !replaceable {
        return Err(error(
            "instrument",
            format!(
                "A {} instrument stays as it is here; the Source panel edits it.",
                instrument_kind(&event.instrument)
            ),
        ));
    }
    let carries = !event.effects.is_empty()
        || !event.sends.is_empty()
        || !event.modulators.is_empty()
        || event.timeline != Timeline::default();
    if carries {
        return Err(error(
            "instrument",
            "A music switch holds no voices; clear this event's sends, effects, modulators and timeline first.",
        ));
    }
    Ok(())
}

/// A music switch in place of what the event plays. A switch brings its table;
/// anything else starts empty on the first labeled parameter, and the save
/// refuses until it has cases, as the note says.
pub(super) fn make(event: &mut AudioEventDefinition) -> Result<(), Diagnostic> {
    may_make(event)?;
    let (parameter, cases, default_event, child) = match &event.instrument {
        Instrument::Switch(switch) => (
            switch.parameter.clone(),
            switch.cases.clone(),
            switch.default_event.clone(),
            switch.child.clone(),
        ),
        _ => (
            event
                .parameters
                .iter()
                .find(|parameter| matches!(parameter.kind, ParameterKind::Labeled { .. }))
                .map(|parameter| parameter.name.clone())
                .unwrap_or_default(),
            Vec::new(),
            None,
            ChildOptions::default(),
        ),
    };
    event.instrument = Instrument::MusicSwitch(MusicSwitchContainer {
        parameter,
        cases,
        default_event,
        rules: Vec::new(),
        stingers: StingerTable::default(),
        child,
    });
    Ok(())
}

/// What a label with no case plays.
pub(super) fn uncased_text(event: &AudioEventDefinition, switch: &MusicSwitchContainer) -> String {
    let uncased: Vec<&str> = labels_of(event, &switch.parameter)
        .unwrap_or_default()
        .iter()
        .filter(|label| !switch.cases.iter().any(|case| case.label == **label))
        .map(String::as_str)
        .collect();
    if uncased.is_empty() {
        return String::new();
    }
    let plays = match &switch.default_event {
        Some(_) => "the default plays",
        None => "nothing plays",
    };
    format!("No case for {}: {plays}.", uncased.join("; "))
}

#[derive(Default)]
struct MatrixPanel {
    pending: Pending,
    rename_from: String,
    rename_to: String,
    from: String,
    to: String,
}

impl MatrixPanel {
    /// What follows from the event and the pair chosen, never a field being typed in.
    fn show_readouts(
        &self,
        host: &PanelHost<'_>,
        event: &AudioEventDefinition,
    ) -> Result<(), String> {
        let Instrument::MusicSwitch(switch) = &event.instrument else {
            return Ok(());
        };
        host.set_text(NOTE, &refusal(event))?;
        host.set_text(UNCASED, &uncased_text(event, switch))?;
        host.set_text(
            ANSWER,
            &answer(
                labels_of(event, &switch.parameter).unwrap_or_default(),
                switch,
                &self.from,
                &self.to,
            ),
        )
    }

    fn show(&self, host: &PanelHost<'_>, event: &AudioEventDefinition) -> Result<(), String> {
        let Instrument::MusicSwitch(switch) = &event.instrument else {
            show_part(host, FIELDS, false)?;
            show_part(host, MAKE, true)?;
            return host.set_text(
                NOTE,
                &format!(
                    "This event plays a {} instrument. Make it a Music Switch to author a transition matrix.",
                    instrument_kind(&event.instrument)
                ),
            );
        };
        show_part(host, FIELDS, true)?;
        show_part(host, MAKE, false)?;
        host.set_text(PARAMETER, &switch.parameter)?;
        host.set_text(CASES, &cases_text(&switch.cases))?;
        host.set_text(DEFAULT, switch.default_event.as_deref().unwrap_or_default())?;
        host.set_text(RULES, &rules_text(&switch.rules))?;
        host.set_text(CHILD_PARAMETERS, &overrides_text(&switch.child.parameters))?;
        host.set_text(
            INHERITS,
            &format!(
                "Each segment {}",
                inherits_text(switch.child.inherit_parameters, switch.child.inherit_bus)
            ),
        )?;
        self.show_readouts(host, event)
    }

    /// Write `edit` with the texts still waiting, or report why not and write
    /// nothing, keeping those texts for the next try.
    fn commit(
        &mut self,
        host: &mut PanelHost<'_>,
        edit: impl FnOnce(&mut AudioEventDefinition) -> Result<(), Diagnostic>,
    ) -> Result<Option<AudioEventDefinition>, String> {
        let pending = &self.pending;
        let edited = edit_event(host, |event| apply_edits(event, pending, edit))?;
        if edited.is_some() {
            self.pending.clear();
        }
        Ok(edited)
    }
}

impl AudioPanel for MatrixPanel {
    fn present(&mut self, host: &mut PanelHost<'_>) -> Result<(), String> {
        self.pending.clear();
        let event: AudioEventDefinition = host.document.read()?;
        self.show(host, &event)
    }

    fn action(&mut self, host: &mut PanelHost<'_>, action: UiAction<'_>) -> Result<(), String> {
        let id = action.authored_id()?;
        let text = action_text(&action)?;
        let clicked = action.event.what() == (UiEventId::Click, UiEventPhase::End);
        match (id, text) {
            (RENAME_FROM, Some(text)) => self.rename_from = text,
            (RENAME_TO, Some(text)) => self.rename_to = text,
            (FROM | TO, Some(text)) => {
                if id == FROM {
                    self.from = text;
                } else {
                    self.to = text;
                }
                self.show_readouts(host, &host.document.read()?)?;
            }
            (MAKE, None) if clicked => {
                if let Some(event) = edit_event(host, make)? {
                    self.show(host, &event)?;
                }
            }
            (RENAME, None) if clicked => {
                let (from, to) = (self.rename_from.clone(), self.rename_to.clone());
                if let Some(event) = self.commit(host, |event| rename_label(event, &from, &to))? {
                    self.rename_from.clear();
                    self.rename_to.clear();
                    host.set_text(RENAME_FROM, "")?;
                    host.set_text(RENAME_TO, "")?;
                    self.show(host, &event)?;
                }
            }
            (_, Some(text)) => {
                self.pending.insert(id.to_owned(), text);
                if let Some(event) = self.commit(host, |_| Ok(()))? {
                    self.show_readouts(host, &event)?;
                }
            }
            (_, None) if clicked => {
                if let Some(event) = self.commit(host, |event| apply_click(event, id))? {
                    self.show(host, &event)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}
