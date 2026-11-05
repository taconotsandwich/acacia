//! The dialogue panel of an event: its arguments and their labels, the lines
//! under them with their weights, and what the engine plays for a set of labels.

use std::collections::BTreeMap;

use acacia_audio::event::{DIALOGUE_WILDCARD, DialogueEntry, DialogueEvent};
use acacia_audio::{
    AudioEventDefinition, Instrument, ParameterDefinition, ParameterFlags, ParameterKind,
};
use acacia_editor_rs::UiAction;
use acacia_editor_rs::ui::{UiEventId, UiEventPhase};

use crate::document::{
    AudioPanel, Diagnostic, PanelHost, action_text, asset_reference_diagnostics, audio_panel,
    document_check, parse_document, parse_valid,
};
use crate::event::{EVENT_DATA_TYPE, names_other_than_event};

mod resolver;

use resolver::Pick;

const ARGUMENTS: &str = "dialogue-arguments";
const ENTRIES: &str = "dialogue-entries";
const FALLBACK: &str = "dialogue-fallback";
const TREE: &str = "dialogue-tree";
const TEST_LABELS: &str = "dialogue-test-labels";
const TEST_SEED: &str = "dialogue-test-seed";
const TEST: &str = "dialogue-test";
const RESULT: &str = "dialogue-result";

const NOT_DIALOGUE: &str = "This event does not play dialogue.";
/// Enough starts for the counts to show the weights.
const TEST_STARTS: usize = 400;
const DEFAULT_SEED: u64 = 1;

acacia_editor_rs::package_asset!("delivery/dialogue.html");

audio_panel! {
    id: "acacia-audio.delivery.dialogue",
    title: "Dialogue",
    data_type: EVENT_DATA_TYPE,
    document: "package://acacia-audio/delivery/dialogue.html",
    landmark: ARGUMENTS,
    order: 120,
    actions: &[ARGUMENTS, ENTRIES, FALLBACK, TEST_LABELS, TEST_SEED, TEST],
    make: || Box::new(DialoguePanel::default()),
}

document_check!(EVENT_DATA_TYPE, check_lines);

/// The engine starts a line as an event and stops on anything else when that line
/// comes up, which a game should not be the first to find out.
fn check_lines(text: &str) -> Vec<Diagnostic> {
    // A document that does not read is the general check's to report.
    let Ok(event) = parse_document::<AudioEventDefinition>(text) else {
        return Vec::new();
    };
    let Instrument::Dialogue(dialogue) = &event.instrument else {
        return Vec::new();
    };
    line_problem(dialogue, &names_other_than_event)
        .map(|problem| Diagnostic::error(Some("instrument"), problem))
        .into_iter()
        .collect()
}

/// Why a line of `dialogue` cannot play, when `no_event` holds one to be no event.
fn line_problem(dialogue: &DialogueEvent, no_event: &dyn Fn(&str) -> bool) -> Option<String> {
    dialogue
        .entries
        .iter()
        .map(|entry| entry.event.as_str())
        .chain(dialogue.fallback.as_deref())
        .find(|line| no_event(line))
        .map(|line| format!("'{line}' is not an event, and a line plays only an event."))
}

/// The text of a new dialogue event named `name` that plays `fallback` until it
/// has lines, or why it could not import.
pub fn dialogue_template(name: &str, fallback: &str) -> Result<String, String> {
    let name = toml::Value::String(name.to_owned());
    let fallback = toml::Value::String(fallback.to_owned());
    let text = format!(
        "type = \"{EVENT_DATA_TYPE}\"\nname = {name}\nbus = \"Master\"\npriority = 128\nmax_instances = 4\nstealing = \"oldest\"\n\n[[parameters]]\nname = \"speaker\"\n\n[parameters.kind]\ntype = \"labeled\"\nlabels = [\"anyone\"]\ndefault = 0\n\n[instrument]\ntype = \"dialogue\"\narguments = [\"speaker\"]\nentries = []\nfallback = {fallback}\n"
    );
    let event = parse_valid(&text, AudioEventDefinition::validate)
        .map_err(|diagnostic| diagnostic.message)?;
    match asset_reference_diagnostics(event.asset_references())
        .into_iter()
        .chain(check_lines(&text))
        .next()
    {
        Some(diagnostic) => Err(diagnostic.message),
        None => Ok(text),
    }
}

/// One line per argument, `speaker: hero, villain`, the form the arguments
/// field shows and takes.
fn format_arguments(parameters: &[ParameterDefinition], dialogue: &DialogueEvent) -> String {
    dialogue
        .arguments
        .iter()
        .map(|argument| {
            let labels = parameters
                .iter()
                .find(|parameter| parameter.name == *argument)
                .and_then(|parameter| match &parameter.kind {
                    ParameterKind::Labeled { labels, .. } => Some(labels.join(", ")),
                    _ => None,
                })
                .unwrap_or_default();
            format!("{argument}: {labels}")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn parse_arguments(text: &str) -> Result<Vec<(String, Vec<String>)>, String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| {
            let (argument, labels) = line
                .split_once(':')
                .ok_or_else(|| format!("'{line}' is not argument: label, label."))?;
            Ok((argument.trim().to_owned(), split_list(labels)))
        })
        .collect()
}

fn split_list(text: &str) -> Vec<String> {
    text.split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_owned)
        .collect()
}

/// One line per entry, `hero, * = project://assets/line.acaciadata @ 3`, the
/// form the entries field shows and takes. A weight of 1 goes unsaid.
fn format_entries(entries: &[DialogueEntry]) -> String {
    entries
        .iter()
        .map(|entry| {
            let path = entry.path.join(", ");
            if entry.weight == 1.0 {
                format!("{path} = {}", entry.event)
            } else {
                format!("{path} = {} @ {}", entry.event, entry.weight)
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn parse_entries(text: &str) -> Result<Vec<DialogueEntry>, String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| {
            let (path, event) = line
                .split_once('=')
                .ok_or_else(|| format!("'{line}' is not label, label = event @ weight."))?;
            let (event, weight) = match event.rsplit_once(" @ ") {
                Some((event, weight)) => (
                    event,
                    weight
                        .trim()
                        .parse()
                        .map_err(|_| format!("'{}' is not a weight.", weight.trim()))?,
                ),
                None => (event, 1.0),
            };
            Ok(DialogueEntry {
                path: split_list(path),
                event: event.trim().to_owned(),
                weight,
            })
        })
        .collect()
}

/// Set the arguments and the labels of their parameters. Entries keep the label
/// an argument of the same name had, and one with no such argument matches
/// every label. In a list of the same length, a name that is new where a name
/// has gone is that argument renamed, with its parameter.
fn set_arguments(
    dialogue: &mut DialogueEvent,
    parameters: &mut Vec<ParameterDefinition>,
    arguments: Vec<(String, Vec<String>)>,
) -> Result<(), String> {
    let old = std::mem::take(&mut dialogue.arguments);
    let new: Vec<String> = arguments.iter().map(|(name, _)| name.clone()).collect();
    let same_length = old.len() == new.len();
    if same_length {
        for (old_name, new_name) in old.iter().zip(&new) {
            if !old.contains(new_name)
                && !new.contains(old_name)
                && let Some(parameter) = parameters.iter_mut().find(|p| p.name == *old_name)
            {
                parameter.name.clone_from(new_name);
            }
        }
    }
    for entry in &mut dialogue.entries {
        entry.path = new
            .iter()
            .enumerate()
            .map(|(position, name)| {
                old.iter()
                    .position(|argument| argument == name)
                    .or(same_length.then_some(position))
                    .and_then(|from| entry.path.get(from))
                    .map_or_else(|| DIALOGUE_WILDCARD.to_owned(), Clone::clone)
            })
            .collect();
    }
    dialogue.arguments = new;
    for (name, labels) in arguments {
        set_labels(parameters, &name, labels)?;
    }
    Ok(())
}

/// Give the parameter `name` these labels, keeping its default label if it stays.
fn set_labels(
    parameters: &mut Vec<ParameterDefinition>,
    name: &str,
    labels: Vec<String>,
) -> Result<(), String> {
    let Some(parameter) = parameters.iter_mut().find(|p| p.name == name) else {
        parameters.push(ParameterDefinition {
            name: name.to_owned(),
            kind: ParameterKind::Labeled { labels, default: 0 },
            flags: ParameterFlags::empty(),
        });
        return Ok(());
    };
    let ParameterKind::Labeled {
        labels: held,
        default,
    } = &mut parameter.kind
    else {
        return Err(format!("'{name}' is a parameter without labels."));
    };
    let kept = held
        .get(*default as usize)
        .and_then(|label| labels.iter().position(|other| other == label));
    *default = kept.unwrap_or(0) as u32;
    *held = labels;
    Ok(())
}

/// The event with the field `id` set from `text`. What could never import stops
/// here, before it reaches the document.
fn edited(
    event: &AudioEventDefinition,
    id: &str,
    text: &str,
) -> Result<AudioEventDefinition, String> {
    let mut event = event.clone();
    let Instrument::Dialogue(dialogue) = &mut event.instrument else {
        return Err(NOT_DIALOGUE.to_owned());
    };
    match id {
        ARGUMENTS => set_arguments(dialogue, &mut event.parameters, parse_arguments(text)?)?,
        ENTRIES => dialogue.entries = parse_entries(text)?,
        FALLBACK => {
            dialogue.fallback = Some(text.trim().to_owned()).filter(|line| !line.is_empty());
        }
        _ => return Err(format!("'{id}' is not a dialogue field.")),
    }
    event.validate().map_err(|error| error.to_string())?;
    Ok(event)
}

/// The entries as a tree over the arguments: exact labels in order, then the
/// wildcard, then each line with its weight, then what plays when none matches.
fn format_tree(dialogue: &DialogueEvent) -> String {
    let mut entries: Vec<&DialogueEntry> = dialogue.entries.iter().collect();
    entries.sort_by_key(|entry| {
        entry
            .path
            .iter()
            .map(|label| (label == DIALOGUE_WILDCARD, label.clone()))
            .collect::<Vec<_>>()
    });

    let mut lines = Vec::new();
    let mut previous: &[String] = &[];
    for entry in entries {
        let shared = entry
            .path
            .iter()
            .zip(previous)
            .take_while(|(left, right)| left == right)
            .count();
        for (depth, (label, argument)) in entry.path.iter().zip(&dialogue.arguments).enumerate() {
            if depth >= shared {
                lines.push(format!("{}{argument}: {label}", "  ".repeat(depth)));
            }
        }
        lines.push(format!(
            "{}{} (weight {})",
            "  ".repeat(entry.path.len()),
            entry.event,
            entry.weight
        ));
        previous = &entry.path;
    }
    lines.push(match &dialogue.fallback {
        Some(fallback) => format!("Fallback: {fallback}"),
        None => "No fallback: a start nothing matches plays nothing.".to_owned(),
    });
    lines.join("\n")
}

/// Each line played, most often first.
fn summary(picks: &[Pick]) -> String {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for pick in picks {
        let line = match pick {
            Ok(line) | Err(line) => line.as_str(),
        };
        *counts.entry(line).or_default() += 1;
    }
    let mut counts: Vec<(&str, usize)> = counts.into_iter().collect();
    counts.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    counts
        .iter()
        .map(|(line, count)| format!("{line}: {count} of {}", picks.len()))
        .collect::<Vec<_>>()
        .join("\n")
}

/// What the engine plays over its starts for the labels in `labels`, one per
/// argument in order.
fn test_labels(event: &AudioEventDefinition, labels: &str, seed: &str) -> Result<String, String> {
    let Instrument::Dialogue(dialogue) = &event.instrument else {
        return Err(NOT_DIALOGUE.to_owned());
    };
    if let Some(problem) = line_problem(dialogue, &names_other_than_event) {
        return Err(problem);
    }
    let labels = split_list(labels);
    if labels.len() != dialogue.arguments.len() {
        return Err(format!(
            "Name one label for each of: {}.",
            dialogue.arguments.join(", ")
        ));
    }
    let seed = match seed.trim() {
        "" => DEFAULT_SEED,
        seed => seed
            .parse()
            .map_err(|_| format!("'{seed}' is not a seed."))?,
    };
    let picks = resolver::rehearse(event, dialogue, &labels, seed, TEST_STARTS)?;
    Ok(summary(&picks))
}

/// The test's labels and seed stay with the panel: they are not the document's.
#[derive(Default)]
struct DialoguePanel {
    labels: String,
    seed: String,
    result: String,
}

impl AudioPanel for DialoguePanel {
    fn present(&mut self, host: &mut PanelHost<'_>) -> Result<(), String> {
        let event: AudioEventDefinition = host.document.read()?;
        let (arguments, entries, fallback, tree) = match &event.instrument {
            Instrument::Dialogue(dialogue) => (
                format_arguments(&event.parameters, dialogue),
                format_entries(&dialogue.entries),
                dialogue.fallback.clone().unwrap_or_default(),
                format_tree(dialogue),
            ),
            _ => (
                String::new(),
                String::new(),
                String::new(),
                NOT_DIALOGUE.to_owned(),
            ),
        };
        host.set_text(ARGUMENTS, &arguments)?;
        host.set_text(ENTRIES, &entries)?;
        host.set_text(FALLBACK, &fallback)?;
        host.set_text(TREE, &tree)?;
        host.set_text(TEST_LABELS, &self.labels)?;
        host.set_text(TEST_SEED, &self.seed)?;
        host.set_text(RESULT, &self.result)
    }

    fn action(&mut self, host: &mut PanelHost<'_>, action: UiAction<'_>) -> Result<(), String> {
        let id = action.authored_id()?;
        if id == TEST {
            if action.event.what() == (UiEventId::Click, UiEventPhase::End) {
                let event: AudioEventDefinition = host.document.read()?;
                self.result =
                    test_labels(&event, &self.labels, &self.seed).unwrap_or_else(|message| message);
                host.set_text(RESULT, &self.result)?;
            }
            return Ok(());
        }
        let Some(text) = action_text(&action)? else {
            return Ok(());
        };
        match id {
            TEST_LABELS => self.labels = text,
            TEST_SEED => self.seed = text,
            _ => {
                let event: AudioEventDefinition = host.document.read()?;
                match edited(&event, id, &text) {
                    Ok(event) => {
                        host.document
                            .stage(|draft: &mut AudioEventDefinition| *draft = event)?;
                        return self.present(host);
                    }
                    Err(message) => host.document.report(Diagnostic::error(Some(id), message)),
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/delivery/dialogue.rs"]
mod tests;
