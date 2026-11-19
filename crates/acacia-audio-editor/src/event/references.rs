//! What an event starts when it plays, whether that ever comes back to it, and
//! whether it takes what the event sets on it. The runtime refuses such a start
//! only when it happens; saving refuses it first, with the runtime's own rules.

use std::collections::HashMap;

use acacia_audio::{AudioEventDefinition, EventCommand, Instrument};

use crate::document::host::{self, AssetInfo};
use crate::document::{Diagnostic, checked_path, document_check, parse_document};

use super::EVENT_DATA_TYPE;

/// How many levels of events the runtime nests, the outermost included.
const DEEPEST: usize = 16;

document_check!(EVENT_DATA_TYPE, check_references);
document_check!(EVENT_DATA_TYPE, check_child_overrides);

fn check_references(text: &str) -> Vec<Diagnostic> {
    // A document that does not read is the general check's to report.
    let Ok(event) = parse_document::<AudioEventDefinition>(text) else {
        return Vec::new();
    };
    reference_problem(&checked_path(), &event, &load_event)
        .map(|problem| Diagnostic::error(Some("instrument"), problem))
        .into_iter()
        .collect()
}

/// The overrides the event sets on the events it starts, by the definition's
/// own check, which import holds it to as well.
fn check_child_overrides(text: &str) -> Vec<Diagnostic> {
    let Ok(event) = parse_document::<AudioEventDefinition>(text) else {
        return Vec::new();
    };
    event
        .validate_child_overrides(|reference| load_event(reference).map(|(_, event)| event))
        .err()
        .map(|error| Diagnostic::error(None, error.to_string()))
        .into_iter()
        .collect()
}

/// The asset a reference names, in the forms the importer resolves. A package
/// or builtin key names nothing in the project.
pub(crate) fn referenced_asset(reference: &str) -> Result<Option<AssetInfo>, String> {
    if reference.starts_with("pkg://") || reference.starts_with("builtin://") {
        return Ok(None);
    }
    match reference.strip_prefix("project://") {
        Some(key) => host::asset_at_path(key.split('#').next().unwrap_or(key)),
        None => host::asset(reference),
    }
}

/// The event document a reference names, with the path that identifies it
/// whichever way it is referred to. Anything else starts nothing further.
fn load_event(reference: &str) -> Option<(String, AudioEventDefinition)> {
    let asset = referenced_asset(reference).ok()??;
    if !asset.path.ends_with(".acaciadata") {
        return None;
    }
    let bytes = host::read_bytes(&asset.id).ok()?;
    let event = parse_document(std::str::from_utf8(&bytes).ok()?).ok()?;
    Some((asset.path, event))
}

/// Whether a reference names an asset of the project that is no event. One that
/// names nothing is the reference checks' to report.
pub(crate) fn names_other_than_event(reference: &str) -> bool {
    matches!(referenced_asset(reference), Ok(Some(_))) && load_event(reference).is_none()
}

fn starts(command: &EventCommand) -> bool {
    matches!(command, EventCommand::StartEvent { .. })
}

/// The references that playing `event` nests under it, clips among them. A
/// stop or a parameter reaches only what already runs, and a transition hands
/// over to its destination, so the runtime holds none of those to its limits.
pub(super) fn started_references(event: &AudioEventDefinition) -> Vec<String> {
    let mut started = event.clone();
    started.effects.clear();
    started.timeline.transitions.clear();
    started
        .timeline
        .actions
        .retain(|action| starts(&action.command));
    match &mut started.instrument {
        Instrument::Command { command } if !starts(command) => {
            started.instrument = Instrument::Programmer {
                name: String::new(),
            };
        }
        Instrument::MusicSwitch(music) => music.rules.clear(),
        _ => {}
    }
    started
        .asset_references()
        .map(str::to_owned)
        .collect::<Vec<_>>()
}

/// Why the runtime would refuse to play `event`, the document at `own`, in what
/// it nests: a cycle, or more levels than it plays. `load` finds the event a
/// reference names, and what identifies it.
pub(super) fn reference_problem(
    own: &str,
    event: &AudioEventDefinition,
    load: &impl Fn(&str) -> Option<(String, AudioEventDefinition)>,
) -> Option<String> {
    let mut walk = Walk {
        load,
        path: vec![own.to_owned()],
        levels: HashMap::new(),
    };
    match walk.levels_under(event) {
        Err(problem) => Some(problem),
        Ok(levels) if levels >= DEEPEST => Some(format!(
            "This event nests {} levels of events, and the runtime plays {DEEPEST}.",
            levels + 1
        )),
        Ok(_) => None,
    }
}

struct Walk<'a, L> {
    load: &'a L,
    /// The events from the document down to the one being walked.
    path: Vec<String>,
    /// How far each finished event nests, so a shared event is walked once.
    levels: HashMap<String, usize>,
}

impl<L: Fn(&str) -> Option<(String, AudioEventDefinition)>> Walk<'_, L> {
    fn levels_under(&mut self, event: &AudioEventDefinition) -> Result<usize, String> {
        let mut deepest = 0;
        for reference in started_references(event) {
            let Some((identity, child)) = (self.load)(&reference) else {
                continue;
            };
            if self.path.contains(&identity) {
                self.path.push(identity);
                return Err(format!(
                    "event reference cycle: {}",
                    self.path.join(" starts ")
                ));
            }
            let levels = match self.levels.get(&identity) {
                Some(levels) => *levels,
                None => {
                    self.path.push(identity.clone());
                    let levels = self.levels_under(&child)?;
                    self.path.pop();
                    self.levels.insert(identity, levels);
                    levels
                }
            };
            deepest = deepest.max(levels + 1);
        }
        Ok(deepest)
    }
}
