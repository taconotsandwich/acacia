//! The modulator panel: what moves an event's sound on its own, from an LFO, an
//! envelope, a random source or the level of another bus.

use acacia_audio::{AudioEventDefinition, BusId, ModulationTarget, Modulator, ModulatorSource};
use acacia_bindgen::audio_bus_gen::{AudioBusEntry, load_audio_bus_config};
use acacia_editor_rs::ui::{UiEventId, UiEventPhase};
use acacia_editor_rs::{EditorContext, UiAction};

use crate::document::{
    AudioPanel, Diagnostic, MIXER_SETTINGS_PATH, PanelHost, action_text, audio_panel,
    document_check, parse_document,
};
use crate::event::EVENT_DATA_TYPE;

use super::modulator_form::{
    ATTACK, CEILING, COMBINATIONS, DECAY, FLOOR, FREQUENCY, HOLD, INVERT, KEY_BUS, MASTER_ID, MAX,
    MIN, ModulatorForm, PHASE, RATE, RELEASE, SEED, SETTINGS, SOURCES, SUSTAIN, TAPS, WAVEFORM,
    WAVEFORMS, bus_text, name_of, target_text,
};
use super::write_event;

const LIST: &str = "sync-modulator-list";
const PROBLEMS: &str = "sync-modulator-problems";
const LIMITS: &str = "sync-modulator-limits";
const ROW: &str = "sync-modulator-row";
const TARGET: &str = "sync-modulator-target";
const COMBINATION: &str = "sync-modulator-combination";
const SOURCE: &str = "sync-modulator-source";
const ADD: &str = "sync-modulator-add";
const SET: &str = "sync-modulator-set";
const REMOVE: &str = "sync-modulator-remove";

acacia_editor_rs::package_asset!("sync/modulators.html");

audio_panel! {
    id: "acacia-audio.sync.modulators",
    title: "Modulators",
    data_type: EVENT_DATA_TYPE,
    document: "package://acacia-audio/sync/modulators.html",
    landmark: LIST,
    order: 120,
    actions: &[
        ROW, TARGET, COMBINATION, SOURCE, ADD, SET, REMOVE, WAVEFORM, FREQUENCY, PHASE, MIN, MAX,
        ATTACK, HOLD, DECAY, SUSTAIN, RELEASE, RATE, SEED, KEY_BUS, FLOOR, CEILING, INVERT,
    ],
    make: || Box::new(ModulatorPanel { row: 0, form: ModulatorForm::fresh() }),
}

document_check!(EVENT_DATA_TYPE, check_modulators);

/// What saves and plays but does nothing: a key bus that is missing behaves as
/// silence, and a target with nothing to bind to keeps running unbound. A send or
/// effect may still be added while the event plays, so these are warnings.
pub(super) fn modulator_problems(
    event: &AudioEventDefinition,
    buses: &[AudioBusEntry],
) -> Vec<Diagnostic> {
    let declared = |bus: BusId| bus == MASTER_ID || buses.iter().any(|known| known.id == bus.0);
    let mut problems = Vec::new();
    for (index, modulator) in event.modulators.iter().enumerate() {
        if let ModulatorSource::Sidechain { key_bus, .. } = modulator.source
            && !declared(key_bus)
        {
            problems.push(Diagnostic::warning(
                Some(&format!("modulators[{index}].source.key_bus")),
                format!(
                    "Key bus {} is not declared in {MIXER_SETTINGS_PATH}, so this modulator hears silence.",
                    key_bus.0
                ),
            ));
        }
        let field = format!("modulators[{index}].target");
        match modulator.target {
            ModulationTarget::SendLevel { bus, .. } if !declared(bus) => {
                problems.push(Diagnostic::warning(
                    Some(&field),
                    format!(
                        "Send bus {} is not declared in {MIXER_SETTINGS_PATH}, so this modulator scales nothing.",
                        bus.0
                    ),
                ));
            }
            ModulationTarget::SendLevel { bus, tap } => {
                if !event
                    .sends
                    .iter()
                    .any(|send| send.bus == bus && send.tap == tap)
                {
                    problems.push(Diagnostic::warning(
                        Some(&field),
                        format!(
                            "This event has no {} send to {}, so this modulator scales nothing until one is added.",
                            name_of(&TAPS, tap),
                            bus_text(bus, buses)
                        ),
                    ));
                }
            }
            ModulationTarget::EffectParameter { slot, kind, .. } => {
                let holds = event
                    .effects
                    .get(slot)
                    .is_some_and(|effect| effect.effect.kind() == kind);
                if !holds {
                    problems.push(Diagnostic::warning(
                        Some(&field),
                        format!(
                            "Effect slot {slot} holds no {}, so this modulator binds to nothing until one is installed.",
                            kind.name()
                        ),
                    ));
                }
            }
            _ => {}
        }
    }
    problems
}

/// The project's buses as the runtime numbers them. A project with no mixer
/// settings has only Master.
fn project_buses() -> Result<Vec<AudioBusEntry>, String> {
    let context = EditorContext::current()?;
    let root = context.project_root().ok_or("No project is open")?;
    let path = root.join(MIXER_SETTINGS_PATH);
    if !path.exists() {
        return Ok(Vec::new());
    }
    load_audio_bus_config(&path).map_err(|error| error.to_string())
}

/// A text that does not decode is the event check's to report, and buses that
/// cannot be read say nothing about what is missing.
fn check_modulators(text: &str) -> Vec<Diagnostic> {
    let Ok(event) = parse_document::<AudioEventDefinition>(text) else {
        return Vec::new();
    };
    let Ok(buses) = project_buses() else {
        return Vec::new();
    };
    modulator_problems(&event, &buses)
}

fn source_summary(source: &ModulatorSource, buses: &[AudioBusEntry]) -> String {
    match *source {
        ModulatorSource::Lfo {
            waveform,
            frequency_hz,
            min,
            max,
            ..
        } => format!(
            "lfo {} {frequency_hz} Hz, {min} to {max}",
            name_of(&WAVEFORMS, waveform)
        ),
        ModulatorSource::Ahdsr { .. } => "ahdsr".to_string(),
        ModulatorSource::Random {
            min,
            max,
            rate_hz,
            seed,
        } => format!("random {rate_hz} Hz, {min} to {max}, seed {seed}"),
        ModulatorSource::Sidechain {
            key_bus, min, max, ..
        } => format!(
            "sidechain from {}, {min} to {max}",
            bus_text(key_bus, buses)
        ),
    }
}

/// One line of the panel's list.
pub(super) fn modulator_line(
    index: usize,
    modulator: &Modulator,
    buses: &[AudioBusEntry],
) -> String {
    format!(
        "{index}: {} -> {}, {}",
        source_summary(&modulator.source, buses),
        target_text(&modulator.target, buses),
        name_of(&COMBINATIONS, modulator.combination)
    )
}

struct ModulatorPanel {
    row: usize,
    form: ModulatorForm,
}

impl ModulatorPanel {
    /// Bring the panel up to the document, and the fields to the chosen row.
    fn show(&mut self, host: &mut PanelHost<'_>) -> Result<(), String> {
        let event: AudioEventDefinition = host.document.read()?;
        let buses = project_buses();
        let known = buses.as_deref().unwrap_or(&[]);
        let lines: Vec<String> = event
            .modulators
            .iter()
            .enumerate()
            .map(|(index, modulator)| modulator_line(index, modulator, known))
            .collect();
        host.set_text(LIST, &lines.join("\n"))?;
        self.row = self.row.min(event.modulators.len().saturating_sub(1));
        self.form = event
            .modulators
            .get(self.row)
            .map_or_else(ModulatorForm::fresh, |modulator| {
                ModulatorForm::of(modulator, known)
            });
        host.set_text(ROW, &self.row.to_string())?;
        host.set_text(TARGET, &self.form.target)?;
        host.set_text(COMBINATION, &self.form.combination)?;
        host.set_text(SOURCE, &self.form.source)?;
        for (id, _) in SETTINGS {
            host.set_text(id, self.form.text(id))?;
        }
        self.show_taken(host)?;
        let problems = match &buses {
            Ok(buses) => modulator_problems(&event, buses)
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("\n"),
            Err(reason) => reason.clone(),
        };
        host.set_text(PROBLEMS, &problems)
    }

    /// Show the settings the source takes, and the limits of what is typed.
    fn show_taken(&self, host: &mut PanelHost<'_>) -> Result<(), String> {
        let taken = SOURCES
            .iter()
            .find(|(name, ..)| *name == self.form.source.trim())
            .map_or(&[][..], |(_, taken, _)| *taken);
        for (id, _) in SETTINGS {
            let field = format!("{id}-field");
            let element = host
                .presentation
                .find_element(&field)?
                .ok_or_else(|| format!("The panel document has no element '{field}'"))?;
            host.presentation
                .set_visible(element, taken.contains(&id))?;
        }
        host.set_text(LIMITS, &self.form.limits())
    }

    fn field(&mut self, host: &mut PanelHost<'_>, id: &str, text: String) -> Result<(), String> {
        match id {
            ROW if !text.trim().is_empty() => match text.trim().parse() {
                Ok(row) => {
                    self.row = row;
                    return self.show(host);
                }
                Err(_) => host.document.report(Diagnostic::error(
                    None,
                    format!("'{text}' is not a row of the list."),
                )),
            },
            ROW => {}
            TARGET => {
                self.form.target = text;
                return self.show_taken(host);
            }
            SOURCE => {
                self.form.source = text;
                return self.show_taken(host);
            }
            COMBINATION => self.form.combination = text,
            _ => {
                if let Some((known, _)) = SETTINGS.iter().find(|(known, _)| *known == id) {
                    self.form.settings.insert(known, text);
                }
            }
        }
        Ok(())
    }

    fn add(&mut self, host: &mut PanelHost<'_>) -> Result<(), String> {
        let modulator = self.form.modulator(&project_buses()?)?;
        let mut added = 0;
        let saved = write_event(host.document, "Add Modulator", |event| {
            event.modulators.push(modulator);
            added = event.modulators.len() - 1;
            Ok(())
        })?;
        if saved {
            self.row = added;
            self.show(host)?;
        }
        Ok(())
    }

    fn set(&mut self, host: &mut PanelHost<'_>) -> Result<(), String> {
        let modulator = self.form.modulator(&project_buses()?)?;
        let row = self.row;
        let saved = write_event(host.document, "Edit Modulator", |event| {
            *event
                .modulators
                .get_mut(row)
                .ok_or("There is no modulator to edit.")? = modulator;
            Ok(())
        })?;
        if saved {
            self.show(host)?;
        }
        Ok(())
    }

    fn remove(&mut self, host: &mut PanelHost<'_>) -> Result<(), String> {
        let row = self.row;
        let saved = write_event(host.document, "Remove Modulator", |event| {
            if row >= event.modulators.len() {
                return Err("There is no modulator to remove.".to_string());
            }
            event.modulators.remove(row);
            Ok(())
        })?;
        if saved {
            self.show(host)?;
        }
        Ok(())
    }
}

impl AudioPanel for ModulatorPanel {
    fn present(&mut self, host: &mut PanelHost<'_>) -> Result<(), String> {
        self.show(host)
    }

    fn action(&mut self, host: &mut PanelHost<'_>, action: UiAction<'_>) -> Result<(), String> {
        let id = action.authored_id()?;
        if let Some(text) = action_text(&action)? {
            return self.field(host, id, text);
        }
        if action.event.what() != (UiEventId::Click, UiEventPhase::End) {
            return Ok(());
        }
        host.document.clear_diagnostics();
        match id {
            ADD => self.add(host),
            SET => self.set(host),
            REMOVE => self.remove(host),
            _ => Ok(()),
        }
    }
}
