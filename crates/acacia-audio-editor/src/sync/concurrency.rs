//! The concurrency panel: the groups an event joins, how many of it may play, and
//! who yields at the limit. A group's own rule, count and ducking are the mixer's,
//! on its Concurrency page.

use std::collections::BTreeMap;

use acacia_app::SettingsProvider;
use acacia_audio::{AudioConfig, AudioEventDefinition, Instrument, StealingMode};
use acacia_editor_rs::ui::{UiEventId, UiEventPhase};
use acacia_editor_rs::{EditorContext, UiAction};

use crate::document::{
    AudioPanel, Diagnostic, MIXER_SETTINGS_PATH, PanelHost, action_text, audio_panel,
    document_check, parse_document,
};
use crate::event::EVENT_DATA_TYPE;
use crate::mixer::event_group_problems;

use super::modulator_form::{name_of, named};
use super::project::project_documents;
use super::write_event;

const GROUPS: &str = "sync-concurrency-groups";
const MAX_INSTANCES: &str = "sync-concurrency-max-instances";
const PRIORITY: &str = "sync-concurrency-priority";
const STEALING: &str = "sync-concurrency-stealing";
const SET: &str = "sync-concurrency-set";
const KNOWN: &str = "sync-concurrency-known";
const PROBLEMS: &str = "sync-concurrency-problems";

const STEALING_MODES: [(&str, StealingMode); 3] = [
    ("none", StealingMode::None),
    ("oldest", StealingMode::Oldest),
    ("quietest", StealingMode::Quietest),
];

acacia_editor_rs::package_asset!("sync/concurrency.html");

audio_panel! {
    id: "acacia-audio.sync.concurrency",
    title: "Concurrency",
    data_type: EVENT_DATA_TYPE,
    document: "package://acacia-audio/sync/concurrency.html",
    landmark: GROUPS,
    order: 130,
    actions: &[GROUPS, MAX_INSTANCES, PRIORITY, STEALING, SET],
    make: || Box::new(ConcurrencyPanel { form: ConcurrencyForm::default() }),
}

document_check!(EVENT_DATA_TYPE, check_concurrency);

/// The panel's fields as typed.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct ConcurrencyForm {
    pub(super) groups: String,
    pub(super) max_instances: String,
    pub(super) priority: String,
    pub(super) stealing: String,
}

impl ConcurrencyForm {
    pub(super) fn of(event: &AudioEventDefinition) -> Self {
        Self {
            groups: event.concurrency.join("\n"),
            max_instances: event.max_instances.to_string(),
            priority: event.priority.to_string(),
            stealing: name_of(&STEALING_MODES, event.stealing).to_string(),
        }
    }

    /// Put these fields on `event`. A group is its line as written, and the
    /// document's checks hold the result to what the runtime accepts.
    pub(super) fn apply(&self, event: &mut AudioEventDefinition) -> Result<(), String> {
        let max_instances = whole("Instance limit", &self.max_instances)?;
        let priority = whole("Priority", &self.priority)?;
        event.stealing = named(&STEALING_MODES, "a stealing mode", &self.stealing)?;
        event.max_instances = max_instances;
        event.priority = priority;
        event.concurrency = self
            .groups
            .lines()
            .filter(|line| !line.is_empty())
            .map(str::to_string)
            .collect();
        Ok(())
    }
}

fn whole(field: &str, text: &str) -> Result<u8, String> {
    text.trim().parse().map_err(|_| {
        format!(
            "{field} '{}' is not a whole number from 0 to 255.",
            text.trim()
        )
    })
}

/// Whether two group names differ only in case or the spaces around them. The
/// runtime compares names exactly, so these are two groups that look like one.
fn look_alike(a: &str, b: &str) -> bool {
    a != b && a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// What saves and plays but conflicts: settings that each hold on their own and
/// work against each other, here or across the project's other events.
pub(super) fn concurrency_problems(
    event: &AudioEventDefinition,
    others: &[(String, AudioEventDefinition)],
    mixer: &AudioConfig,
) -> Vec<Diagnostic> {
    let voices = mixer.virtual_voices;
    let mut problems = Vec::new();
    for (index, problem) in event_group_problems(event, &mixer.concurrency) {
        problems.push(Diagnostic::warning(
            Some(&format!("concurrency[{index}]")),
            problem,
        ));
    }
    for (index, name) in event.concurrency.iter().enumerate() {
        let field = format!("concurrency[{index}]");
        if let Some(other) = event.concurrency[..index]
            .iter()
            .find(|other| look_alike(other, name))
        {
            problems.push(Diagnostic::warning(
                Some(&field),
                format!("'{other}' and '{name}' look alike but are two groups."),
            ));
        }
        for (path, document) in others {
            if let Some(other) = document
                .concurrency
                .iter()
                .find(|other| look_alike(other, name))
            {
                problems.push(Diagnostic::warning(
                    Some(&field),
                    format!(
                        "{path} joins '{other}', which looks like '{name}' but is another group."
                    ),
                ));
            }
        }
    }
    for (path, document) in others {
        if document.name == event.name
            && (document.max_instances != event.max_instances
                || document.stealing != event.stealing)
        {
            problems.push(Diagnostic::warning(
                Some("max_instances"),
                format!(
                    "{path} is also named '{}', with a limit of {} and {} stealing. Instances of both count together, and each applies its own limit.",
                    event.name,
                    document.max_instances,
                    name_of(&STEALING_MODES, document.stealing),
                ),
            ));
        }
    }
    let owns_voices = matches!(
        event.instrument,
        Instrument::Layered { .. }
            | Instrument::Single { .. }
            | Instrument::Multi { .. }
            | Instrument::Scatterer { .. }
            | Instrument::Programmer { .. }
    );
    if owns_voices && u32::from(event.max_instances) > voices {
        problems.push(Diagnostic::warning(
            Some("max_instances"),
            format!(
                "A limit of {} is above the {voices} voices in {MIXER_SETTINGS_PATH}, so the engine runs out of voices first.",
                event.max_instances
            ),
        ));
    }
    problems
}

/// Every group the project's events join, each with the events in it.
pub(super) fn known_groups(
    event: &AudioEventDefinition,
    others: &[(String, AudioEventDefinition)],
) -> Vec<String> {
    let mut groups: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let events = std::iter::once(event).chain(others.iter().map(|(_, other)| other));
    for member in events {
        for group in &member.concurrency {
            groups.entry(group).or_default().push(&member.name);
        }
    }
    groups
        .into_iter()
        .map(|(group, mut members)| {
            members.sort_unstable();
            members.dedup();
            format!("{group}: {}", members.join(", "))
        })
        .collect()
}

/// The mixer the project's settings declare.
fn project_mixer() -> Result<AudioConfig, String> {
    let context = EditorContext::current()?;
    let root = context.project_root().ok_or("No project is open")?;
    match std::fs::read(root.join(MIXER_SETTINGS_PATH)) {
        Ok(bytes) => {
            let table = acacia_app::decode_authored_settings_table(&bytes)?;
            AudioConfig::from_settings_table(&table).map_err(|error| error.to_string())
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(AudioConfig::default()),
        Err(error) => Err(error.to_string()),
    }
}

/// The conflicts within the document. Those across the project show on the panel,
/// where the document's own path is known.
fn check_concurrency(text: &str) -> Vec<Diagnostic> {
    let Ok(event) = parse_document::<AudioEventDefinition>(text) else {
        return Vec::new();
    };
    let Ok(mixer) = project_mixer() else {
        return Vec::new();
    };
    concurrency_problems(&event, &[], &mixer)
}

struct ConcurrencyPanel {
    form: ConcurrencyForm,
}

impl ConcurrencyPanel {
    fn show(&mut self, host: &mut PanelHost<'_>) -> Result<(), String> {
        let event: AudioEventDefinition = host.document.read()?;
        self.form = ConcurrencyForm::of(&event);
        host.set_text(GROUPS, &self.form.groups)?;
        host.set_text(MAX_INSTANCES, &self.form.max_instances)?;
        host.set_text(PRIORITY, &self.form.priority)?;
        host.set_text(STEALING, &self.form.stealing)?;
        let documents = project_documents()?;
        let path = host.document.path();
        let others: Vec<_> = documents
            .events
            .into_iter()
            .filter(|(other, _)| other != path)
            .collect();
        let known = known_groups(&event, &others).join("\n");
        host.set_text(KNOWN, &known)?;
        let mut lines: Vec<String> = concurrency_problems(&event, &others, &project_mixer()?)
            .iter()
            .map(ToString::to_string)
            .collect();
        lines.extend(documents.unreadable);
        host.set_text(PROBLEMS, &lines.join("\n"))
    }
}

impl AudioPanel for ConcurrencyPanel {
    fn present(&mut self, host: &mut PanelHost<'_>) -> Result<(), String> {
        self.show(host)
    }

    fn action(&mut self, host: &mut PanelHost<'_>, action: UiAction<'_>) -> Result<(), String> {
        let id = action.authored_id()?;
        if let Some(text) = action_text(&action)? {
            match id {
                GROUPS => self.form.groups = text,
                MAX_INSTANCES => self.form.max_instances = text,
                PRIORITY => self.form.priority = text,
                STEALING => self.form.stealing = text,
                _ => {}
            }
            return Ok(());
        }
        if action.event.what() != (UiEventId::Click, UiEventPhase::End) || id != SET {
            return Ok(());
        }
        host.document.clear_diagnostics();
        let form = self.form.clone();
        if write_event(host.document, "Set Concurrency", |event| form.apply(event))? {
            self.show(host)?;
        }
        Ok(())
    }
}
