//! Which rule a move follows and why. The order is the runtime's own: the panel
//! asks `rule_for`, and only words what it answers.

use acacia_audio::Fade;
use acacia_audio_device::{
    event::music_switch::MusicRuleMatch, event::music_switch::MusicSwitchContainer,
    event::music_switch::MusicTransitionRule, event::stinger::MusicSync,
};

use super::super::fields::fade_text;
use super::rows::rule_row;

/// How the panel names content no case holds.
const DEFAULT_SIDE: &str = "(default)";

/// The rows of every rule that fits a move, the one the runtime follows first.
/// Each next one is what `rule_for` would pick were those before it gone.
pub(in crate::music) fn applicable(
    switch: &MusicSwitchContainer,
    from: Option<&str>,
    to: Option<&str>,
) -> Vec<usize> {
    let mut rest = switch.clone();
    let mut rows: Vec<usize> = (0..switch.rules.len()).collect();
    let mut order = Vec::new();
    while let Some(pick) = rest.rule_for(from, to) {
        rest.rules.remove(pick);
        order.push(rows.remove(pick));
    }
    order
}

fn named_sides(rule: &MusicTransitionRule) -> usize {
    [&rule.from, &rule.to]
        .into_iter()
        .filter(|side| matches!(side, MusicRuleMatch::Case { .. }))
        .count()
}

fn moves(rule: &MusicTransitionRule) -> String {
    let when = match &rule.sync {
        MusicSync::Immediate => "at once".to_owned(),
        MusicSync::NextBeat => "at the next beat".to_owned(),
        MusicSync::NextBar => "at the next bar".to_owned(),
        MusicSync::NextCue { name } => format!("at the next cue '{name}'"),
        MusicSync::ExitCue => "at the exit cue".to_owned(),
    };
    let fades = if rule.fade_out == Fade::NONE && rule.fade_in == Fade::NONE {
        "with no fades".to_owned()
    } else {
        format!(
            "fading out over {} and in over {}",
            fade_text(rule.fade_out),
            fade_text(rule.fade_in)
        )
    };
    let mut moves = format!("It moves {when}, {fades}");
    if let Some(bridge) = &rule.bridge {
        moves += &format!(", through the bridge {bridge}");
    }
    if let Some(marker) = &rule.destination_marker {
        moves += &format!(", entering at the marker '{marker}'");
    }
    moves.push('.');
    moves
}

/// The lines naming the rule a move follows and why.
fn followed(switch: &MusicSwitchContainer, from: Option<&str>, to: Option<&str>) -> Vec<String> {
    let order = applicable(switch, from, to);
    let Some((&winner, passed)) = order.split_first() else {
        return vec!["No rule applies: the music moves at once with no fades.".to_owned()];
    };
    let rule = &switch.rules[winner];
    let rank = named_sides(rule);
    let mut lines = vec![format!("Rule {}: {}", winner + 1, rule_row(rule))];
    lines.push(
        match rank {
            2 => "It names both labels, which goes first.",
            1 => "No rule names both labels; it names one of them.",
            _ => "No rule names either label, so Any to Any applies.",
        }
        .to_owned(),
    );
    if let Some(tied) = passed
        .first()
        .filter(|next| named_sides(&switch.rules[**next]) == rank)
    {
        lines.push(format!(
            "Rule {} ranks the same; the earlier in the list wins.",
            tied + 1
        ));
    }
    if !passed.is_empty() {
        let rows: Vec<String> = passed.iter().map(|row| (row + 1).to_string()).collect();
        lines.push(format!("Passed over: rule {}.", rows.join(", rule ")));
    }
    lines.push(moves(rule));
    lines
}

/// What a typed side means to the runtime: a case's label, or None for content no
/// case holds. A label with no case plays the default, as `(default)` says.
fn side<'a>(
    labels: &[String],
    switch: &'a MusicSwitchContainer,
    text: &str,
) -> Result<Option<&'a str>, String> {
    let text = text.trim();
    if let Some(case) = switch.cases.iter().find(|case| case.label.trim() == text) {
        return Ok(Some(&case.label));
    }
    if text == DEFAULT_SIDE || labels.iter().any(|label| label.trim() == text) {
        return Ok(None);
    }
    Err(format!(
        "'{text}' is no label of '{}'. Name a case, a label with no case, or {DEFAULT_SIDE}.",
        switch.parameter
    ))
}

/// The panel's answer for a typed pair: what plays on each side of `labels`, and
/// the rule the runtime follows between them.
pub(in crate::music) fn answer(
    labels: &[String],
    switch: &MusicSwitchContainer,
    from: &str,
    to: &str,
) -> String {
    if from.trim().is_empty() || to.trim().is_empty() {
        return "Name a from and a to, and this says which rule the runtime follows.".to_owned();
    }
    let (from, to) = match (side(labels, switch, from), side(labels, switch, to)) {
        (Ok(from), Ok(to)) => (from, to),
        (Err(reason), _) | (_, Err(reason)) => return reason,
    };
    let plays = |side: Option<&str>| match side {
        Some(label) => switch
            .cases
            .iter()
            .find(|case| case.label == label)
            .map(|case| case.event.as_str()),
        None => switch.default_event.as_deref(),
    };
    let named = |side: Option<&'_ str>| side.unwrap_or(DEFAULT_SIDE).to_owned();
    let mut lines = vec![format!("From {} to {}:", named(from), named(to))];
    if plays(from) == plays(to) {
        lines.push("Both sides play the same, so nothing moves and no rule fires.".to_owned());
    } else if plays(from).is_none() {
        lines.push(
            "Nothing plays on the from side, so the destination starts with no rule applied."
                .to_owned(),
        );
    } else {
        lines.extend(followed(switch, from, to));
        if plays(to).is_none() {
            lines.push(
                if switch.rule_for(from, to).is_some() {
                    "Nothing plays on the to side: the segment retires at once with this rule's fade_out, and its sync is not applied."
                } else {
                    "Nothing plays on the to side: the segment retires at once."
                }
                .to_owned(),
            );
        }
    }
    lines.join("\n")
}
