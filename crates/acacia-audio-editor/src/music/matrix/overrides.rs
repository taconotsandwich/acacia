//! What a music switch sets on the events it starts. The runtime refuses a start
//! whose override the event cannot take, and the switch then plays nothing, so
//! saving refuses it first, by the runtime's own rule.

use std::collections::BTreeSet;

use acacia_audio::event::MusicSwitchContainer;
use acacia_audio::{AudioEventDefinition, Instrument};

use crate::document::{Diagnostic, document_check, parse_document};
use crate::event::{EVENT_DATA_TYPE, load_event};

const FIELD: &str = "instrument.child.parameters";

document_check!(EVENT_DATA_TYPE, check_overrides);

fn check_overrides(text: &str) -> Vec<Diagnostic> {
    // A document that does not read is the general check's to report.
    let Ok(event) = parse_document::<AudioEventDefinition>(text) else {
        return Vec::new();
    };
    let Instrument::MusicSwitch(switch) = &event.instrument else {
        return Vec::new();
    };
    let load = |reference: &str| load_event(reference).map(|(_, event)| event);
    refused_overrides(switch, &load)
        .into_iter()
        .map(|problem| Diagnostic::error(Some(FIELD), problem))
        .collect()
}

/// Why the events `switch` starts refuse what it sets on them: its cases, its
/// default and the bridges of its rules. `load` finds the event a reference names;
/// one it does not find is the reference checks' to report.
pub(in crate::music) fn refused_overrides(
    switch: &MusicSwitchContainer,
    load: &impl Fn(&str) -> Option<AudioEventDefinition>,
) -> Vec<String> {
    let cases = switch.cases.iter().map(|case| case.event.as_str());
    let bridges = switch
        .rules
        .iter()
        .filter_map(|rule| rule.bridge.as_deref());
    let started: BTreeSet<&str> = cases
        .chain(switch.default_event.as_deref())
        .chain(bridges)
        .collect();
    let mut refused = Vec::new();
    for reference in started {
        let Some(event) = load(reference) else {
            continue;
        };
        for (name, value) in &switch.child.parameters {
            if let Err(reason) = event.validate_override(name, *value) {
                refused.push(format!(
                    "{reference} cannot take the override '{name}', so the switch would start nothing: {reason}"
                ));
            }
        }
    }
    refused
}
