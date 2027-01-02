//! A state group's states, their snapshots and its transition table, planned as
//! text over the typed group. The group's own validation is the only rule for
//! what a group may hold; the rest here says why before a dangling name exists.

use acacia_audio::{AudioFade, AudioStateEntry, AudioStateGroup, AudioStateTransition, CurveShape};

use super::error::MixerDocumentError;
use acacia_audio_session_editor::document::{document_table, merge_document};

/// `text` with `edit` made to its group, if the group is still valid after it.
fn edited(
    text: &str,
    edit: impl FnOnce(&mut AudioStateGroup) -> Result<(), MixerDocumentError>,
) -> Result<String, MixerDocumentError> {
    let mut group: AudioStateGroup = toml::from_str(text)?;
    let before = document_table(&group)?;
    edit(&mut group)?;
    group.validate()?;
    let after = document_table(&group)?;
    Ok(merge_document(text, &before, &after)?)
}

fn state_mut<'a>(group: &'a mut AudioStateGroup, name: &str) -> Result<&'a mut AudioStateEntry, MixerDocumentError> {
    group
        .states
        .iter_mut()
        .find(|state| state.name == name)
        .ok_or_else(|| MixerDocumentError::MissingState { name: name.to_owned() })
}

pub fn plan_add_state(text: &str, name: &str) -> Result<String, MixerDocumentError> {
    edited(text, |group| {
        group.states.push(AudioStateEntry {
            name: name.to_string(),
            snapshot: None,
        });
        Ok(())
    })
}

/// Remove `name`. A group needs its default, and a transition from or to the
/// state would dangle: each is for the author to change first, not to lose here.
pub fn plan_remove_state(text: &str, name: &str) -> Result<String, MixerDocumentError> {
    edited(text, |group| {
        state_mut(group, name)?;
        if group.default_state == name {
            return Err(MixerDocumentError::CannotRemoveDefaultState { name: name.to_owned() });
        }
        let used: Vec<String> = group
            .transitions
            .iter()
            .filter(|transition| transition.from == name || transition.to == name)
            .map(|transition| format!("{} to {}", transition.from, transition.to))
            .collect();
        if !used.is_empty() {
            return Err(MixerDocumentError::StateUsedByTransitions {
                name: name.to_owned(),
                transitions: used.join(", "),
            });
        }
        group.states.retain(|state| state.name != name);
        Ok(())
    })
}

/// Rename `name` everywhere the group says it.
pub fn plan_rename_state(text: &str, name: &str, to: &str) -> Result<String, MixerDocumentError> {
    edited(text, |group| {
        state_mut(group, name)?;
        for state in &mut group.states {
            if state.name == name {
                state.name = to.to_string();
            }
        }
        if group.default_state == name {
            group.default_state = to.to_string();
        }
        for transition in &mut group.transitions {
            if transition.from == name {
                transition.from = to.to_string();
            }
            if transition.to == name {
                transition.to = to.to_string();
            }
        }
        Ok(())
    })
}

pub fn plan_set_default_state(text: &str, name: &str) -> Result<String, MixerDocumentError> {
    edited(text, |group| {
        group.default_state = name.to_string();
        Ok(())
    })
}

/// Hold `reference` while `state` is current; `None` leaves the mix as authored.
pub fn plan_map_snapshot(text: &str, state: &str, reference: Option<String>) -> Result<String, MixerDocumentError> {
    edited(text, |group| {
        state_mut(group, state)?.snapshot = reference;
        Ok(())
    })
}

/// Fade from `from` to `to` over `fade`, replacing what the table gave the pair.
pub fn plan_set_transition(text: &str, from: &str, to: &str, fade: AudioFade) -> Result<String, MixerDocumentError> {
    edited(text, |group| {
        match group
            .transitions
            .iter_mut()
            .find(|transition| transition.from == from && transition.to == to)
        {
            Some(transition) => transition.fade = fade,
            None => group.transitions.push(AudioStateTransition {
                from: from.to_string(),
                to: to.to_string(),
                fade,
            }),
        }
        Ok(())
    })
}

pub fn plan_remove_transition(text: &str, from: &str, to: &str) -> Result<String, MixerDocumentError> {
    edited(text, |group| {
        let count = group.transitions.len();
        group
            .transitions
            .retain(|transition| transition.from != from || transition.to != to);
        if group.transitions.len() == count {
            return Err(MixerDocumentError::MissingTransition {
                from: from.to_owned(),
                to: to.to_owned(),
            });
        }
        Ok(())
    })
}

pub fn plan_set_default_transition(text: &str, fade: AudioFade) -> Result<String, MixerDocumentError> {
    edited(text, |group| {
        group.default_transition = fade;
        Ok(())
    })
}

const SHAPES: [(&str, CurveShape); 7] = [
    ("linear", CurveShape::Linear),
    ("ease_in", CurveShape::EaseIn),
    ("ease_out", CurveShape::EaseOut),
    ("s_curve", CurveShape::SCurve),
    ("log", CurveShape::Log),
    ("exponential", CurveShape::Exponential),
    ("constant", CurveShape::Constant),
];

const SHAPE_NAMES: &str = "linear, ease_in, ease_out, s_curve, log, exponential, constant";

fn shape_name(shape: CurveShape) -> &'static str {
    SHAPES
        .iter()
        .find(|(_, known)| *known == shape)
        .map_or("linear", |(name, _)| name)
}

/// A fade from what the page typed. A blank shape is linear.
pub fn parse_fade(seconds: &str, shape: &str) -> Result<AudioFade, MixerDocumentError> {
    let seconds = seconds
        .parse()
        .map_err(|source| MixerDocumentError::InvalidFadeSeconds {
            value: seconds.to_owned(),
            source,
        })?;
    let shape = match shape {
        "" => CurveShape::Linear,
        typed => SHAPES
            .iter()
            .find(|(name, _)| *name == typed)
            .map(|(_, shape)| *shape)
            .ok_or_else(|| MixerDocumentError::InvalidFadeShape {
                value: typed.to_owned(),
                expected: SHAPE_NAMES,
            })?,
    };
    Ok(AudioFade::new(seconds, shape))
}

fn fade_text(fade: AudioFade) -> String {
    format!("{} s {}", fade.seconds, shape_name(fade.shape))
}

/// Each state and the snapshot it holds. `problem` says why a reference does not
/// name a snapshot of this project: it stays as written, and the page says so.
pub fn states_text(group: &AudioStateGroup, problem: impl Fn(&str) -> Option<String>) -> String {
    group
        .states
        .iter()
        .map(|state| {
            let default = if state.name == group.default_state {
                " (default)"
            } else {
                ""
            };
            let holds = match &state.snapshot {
                None => "leaves the mix as authored".to_string(),
                Some(reference) => match problem(reference) {
                    None => format!("holds {reference}"),
                    Some(problem) => format!("holds {reference}: {problem}"),
                },
            };
            format!("{}{default}: {holds}", state.name)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The fade of every change of state, which the group's default fills.
pub fn transitions_text(group: &AudioStateGroup) -> String {
    let mut lines = vec![format!("Default: {}", fade_text(group.default_transition))];
    for from in &group.states {
        for to in group.states.iter().filter(|to| to.name != from.name) {
            let set = group
                .transitions
                .iter()
                .find(|transition| transition.from == from.name && transition.to == to.name);
            lines.push(match set {
                Some(transition) => format!("{} to {}: {}", from.name, to.name, fade_text(transition.fade)),
                None => format!("{} to {}: default", from.name, to.name),
            });
        }
    }
    lines.join("\n")
}
