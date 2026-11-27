//! A transition rule as a row of text: its two sides, then whatever differs from
//! the runtime's defaults.
//!
//! `<from> -> <to>`, each side a label or `Any`, followed by any of
//! `sync=<sync>`, `fade_out=<seconds> [shape]`, `fade_in=<seconds> [shape]`,
//! `bridge=<event>` and `marker=<name>`. A name the row could not tell apart from
//! its own grammar, such as a label holding a comma or one named `Any`, goes in
//! double quotes, with `\"`, `\\`, `\n` and `\r` inside them.

use acacia_audio::Fade;
use acacia_audio_event_model::{
    music_switch::MusicRuleMatch, music_switch::MusicTransitionRule, stinger::MusicSync,
};

use acacia_audio_session_editor::document::Diagnostic;

use super::super::fields::{error, fade_text, first_word, parse_fade, parse_sync, rows, sync_text};

const FIELD: &str = "rules";
const ANY: &str = "Any";

fn needs_quotes(name: &str) -> bool {
    name.is_empty()
        || name == ANY
        || name.trim() != name
        || name.contains("->")
        || name.contains([',', '"', '\\', '\n', '\r'])
}

fn quoted(name: &str) -> String {
    if !needs_quotes(name) {
        return name.to_owned();
    }
    let escaped = name
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\r', "\\r");
    format!("\"{escaped}\"")
}

/// A name as written: bare, or in the double quotes [`quoted`] puts it in.
fn unquoted(text: &str) -> Result<String, Diagnostic> {
    let text = text.trim();
    let Some(inner) = text.strip_prefix('"') else {
        return Ok(text.to_owned());
    };
    let mut name = String::new();
    let mut chars = inner.chars();
    while let Some(next) = chars.next() {
        match next {
            '"' if chars.as_str().is_empty() => return Ok(name),
            '"' => break,
            '\\' => match chars.next() {
                Some('n') => name.push('\n'),
                Some('r') => name.push('\r'),
                Some(escaped) => name.push(escaped),
                None => break,
            },
            other => name.push(other),
        }
    }
    Err(error(
        FIELD,
        format!("{text} does not end at its closing quote."),
    ))
}

/// `text` divided at each `separator` outside double quotes.
fn split_outside_quotes<'a>(text: &'a str, separator: &str) -> Vec<&'a str> {
    let mut parts = Vec::new();
    let (mut start, mut inside, mut escaped) = (0, false, false);
    for (index, next) in text.char_indices() {
        match next {
            _ if escaped => escaped = false,
            '\\' if inside => escaped = true,
            '"' => inside = !inside,
            _ if !inside && index >= start && text[index..].starts_with(separator) => {
                parts.push(&text[start..index]);
                start = index + separator.len();
            }
            _ => {}
        }
    }
    parts.push(&text[start..]);
    parts
}

fn parse_side(text: &str) -> Result<MusicRuleMatch, Diagnostic> {
    if text.trim() == ANY {
        return Ok(MusicRuleMatch::Any);
    }
    Ok(MusicRuleMatch::Case {
        label: unquoted(text)?,
    })
}

fn side_text(side: &MusicRuleMatch) -> String {
    match side {
        MusicRuleMatch::Any => ANY.to_owned(),
        MusicRuleMatch::Case { label } => quoted(label),
    }
}

fn parse_rule_sync(text: &str) -> Result<MusicSync, Diagnostic> {
    match first_word(text) {
        ("next_cue", name) if !name.is_empty() => Ok(MusicSync::NextCue {
            name: unquoted(name)?,
        }),
        _ => parse_sync(FIELD, text),
    }
}

fn rule_sync_text(sync: &MusicSync) -> String {
    match sync {
        MusicSync::NextCue { name } => format!("next_cue {}", quoted(name)),
        other => sync_text(other),
    }
}

fn parse_rule(row: &str) -> Result<MusicTransitionRule, Diagnostic> {
    let parts = split_outside_quotes(row, ",");
    let sides = split_outside_quotes(parts[0], "->");
    let [from, to] = sides.as_slice() else {
        return Err(error(
            FIELD,
            format!(
                "'{row}' is not <from> -> <to>. A label holding a comma or an arrow goes in double quotes."
            ),
        ));
    };
    let mut rule = MusicTransitionRule {
        from: parse_side(from)?,
        to: parse_side(to)?,
        sync: MusicSync::default(),
        fade_out: Fade::default(),
        fade_in: Fade::default(),
        bridge: None,
        destination_marker: None,
    };
    for part in &parts[1..] {
        let (key, value) = part
            .split_once('=')
            .ok_or_else(|| error(FIELD, format!("'{}' is not <key>=<value>.", part.trim())))?;
        match key.trim() {
            "sync" => rule.sync = parse_rule_sync(value)?,
            "fade_out" => rule.fade_out = parse_fade(FIELD, value)?,
            "fade_in" => rule.fade_in = parse_fade(FIELD, value)?,
            "bridge" => rule.bridge = Some(unquoted(value)?),
            "marker" => rule.destination_marker = Some(unquoted(value)?),
            other => {
                return Err(error(
                    FIELD,
                    format!("'{other}' is not sync, fade_out, fade_in, bridge or marker."),
                ));
            }
        }
    }
    Ok(rule)
}

pub(in crate::music) fn parse_rules(text: &str) -> Result<Vec<MusicTransitionRule>, Diagnostic> {
    rows(text).iter().map(|row| parse_rule(row)).collect()
}

pub(in crate::music) fn rule_row(rule: &MusicTransitionRule) -> String {
    let mut row = format!("{} -> {}", side_text(&rule.from), side_text(&rule.to));
    if rule.sync != MusicSync::default() {
        row += &format!(", sync={}", rule_sync_text(&rule.sync));
    }
    if rule.fade_out != Fade::default() {
        row += &format!(", fade_out={}", fade_text(rule.fade_out));
    }
    if rule.fade_in != Fade::default() {
        row += &format!(", fade_in={}", fade_text(rule.fade_in));
    }
    if let Some(bridge) = &rule.bridge {
        row += &format!(", bridge={}", quoted(bridge));
    }
    if let Some(marker) = &rule.destination_marker {
        row += &format!(", marker={}", quoted(marker));
    }
    row
}

pub(in crate::music) fn rules_text(rules: &[MusicTransitionRule]) -> String {
    rules.iter().map(rule_row).collect::<Vec<_>>().join("\n")
}
