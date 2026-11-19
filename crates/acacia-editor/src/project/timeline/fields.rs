use std::collections::BTreeSet;

use acacia_import::ProjectImportService;
use toml_edit::{Item, Table};

use crate::state::{EditorState, TimelineFieldView, TimelineKeyView, TimelineMarkerView};

use super::super::curve_keys::key_value_text;
use super::super::curve_keys::{CurveKeyEdit, CurveRules, apply_key_edit};
use super::super::{AssetFilesystemOperation, EditorProjectError};
use super::defaults::{timeline_ensure_slot, timeline_release_slot};
use super::document::{
    edit_timeline_document_journaled, timeline_array_of_tables, timeline_find_clip_mut,
    timeline_find_track,
};
use super::keys::clip_local_length;
use super::schema::{
    CLIP_START, CLIP_TIMING, CURVE_FIELDS, FieldKind, FieldRule, MARKER_FIELDS, TRACK_FIELDS,
    TrackTarget, control_slot_kind, track_schema,
};
use super::timeline_number_f64;

/// What a field edit addresses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TimelineFieldTarget {
    Track { track: String },
    Clip { track: String, clip: String },
    Marker { id: String },
}

/// The fields a clip of `track_type` holds.
fn clip_rules(track_type: &str) -> Vec<FieldRule> {
    let schema = track_schema(track_type);
    let mut rules = vec![CLIP_START];
    if schema.timed {
        rules.extend_from_slice(CLIP_TIMING);
    }
    if schema.curve {
        rules.extend_from_slice(CURVE_FIELDS);
    }
    rules.extend_from_slice(schema.clip);
    rules
}

fn track_rules(track_type: &str) -> Vec<FieldRule> {
    let mut rules = TRACK_FIELDS.to_vec();
    rules.extend_from_slice(track_schema(track_type).track);
    rules
}

fn invalid(message: impl Into<String>) -> EditorProjectError {
    EditorProjectError::InvalidTimelineEdit(message.into())
}

fn find_rule(rules: &[FieldRule], key: &str) -> Result<FieldRule, EditorProjectError> {
    rules
        .iter()
        .find(|rule| rule.key == key)
        .copied()
        .ok_or_else(|| EditorProjectError::UnknownTimelineField(key.to_string()))
}

fn number(key: &str, text: &str, positive: bool) -> Result<f64, EditorProjectError> {
    let value = text
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite() && *value >= 0.0 && (!positive || *value > 0.0));
    let least = if positive { "above 0" } else { "0 or more" };
    value.ok_or_else(|| invalid(format!("{key} must be a number {least}")))
}

/// `key=value; other=value`. A value cannot hold a `;`.
fn parse_payload(text: &str) -> Result<toml_edit::Item, EditorProjectError> {
    let mut payload = toml_edit::InlineTable::new();
    for part in text.split(';').filter(|part| !part.trim().is_empty()) {
        let (key, value) = part
            .split_once('=')
            .ok_or_else(|| invalid(format!("'{}' is not key=value", part.trim())))?;
        payload.insert(key.trim(), value.trim().into());
    }
    Ok(Item::Value(toml_edit::Value::InlineTable(payload)))
}

/// Write a field that is not a binding slot.
fn write_plain(table: &mut Table, rule: FieldRule, text: &str) -> Result<(), EditorProjectError> {
    let key = rule.key;
    if text.is_empty() && rule.kind != FieldKind::AssetText {
        if rule.required {
            return Err(invalid(format!("{} must not be empty", rule.label)));
        }
        table.remove(key);
        return Ok(());
    }
    let item = match rule.kind {
        FieldKind::Text | FieldKind::AssetText | FieldKind::Suggest(_) => toml_edit::value(text),
        FieldKind::Time => toml_edit::value(number(rule.label, text, false)?),
        FieldKind::Positive => toml_edit::value(number(rule.label, text, true)?),
        FieldKind::Choice(choices) => {
            if !choices.contains(&text) {
                return Err(invalid(format!("'{text}' is not a {}", rule.label)));
            }
            toml_edit::value(text)
        }
        FieldKind::Flag => toml_edit::value(
            text.parse::<bool>()
                .map_err(|_| invalid(format!("{} must be true or false", rule.label)))?,
        ),
        FieldKind::Payload => parse_payload(text)?,
        FieldKind::Slot(_) | FieldKind::ModeSlot | FieldKind::AnySlot => {
            unreachable!("binding slots are written with their slot")
        }
    };
    table.insert(key, item);
    Ok(())
}

fn string_field(table: &Table, key: &str) -> Option<String> {
    table.get(key).and_then(Item::as_str).map(str::to_string)
}

fn locate<'a>(
    document: &'a mut toml_edit::DocumentMut,
    asset: &str,
    target: &TimelineFieldTarget,
) -> Result<(String, &'a mut Table), EditorProjectError> {
    match target {
        TimelineFieldTarget::Track { track } => {
            let tracks = timeline_array_of_tables(document.as_table_mut(), "tracks")?;
            let index = timeline_find_track(tracks, track).ok_or_else(|| {
                EditorProjectError::TimelineTrackNotFound {
                    asset: asset.to_string(),
                    track: track.clone(),
                }
            })?;
            let table = tracks.get_mut(index).expect("track index in range");
            let track_type = string_field(table, "type").unwrap_or_default();
            Ok((track_type, table))
        }
        TimelineFieldTarget::Clip { track, clip } => {
            timeline_find_clip_mut(document, asset, track, clip)
        }
        TimelineFieldTarget::Marker { id } => {
            let markers = timeline_array_of_tables(document.as_table_mut(), "markers")?;
            let table = markers
                .iter_mut()
                .find(|marker| marker.get("id").and_then(Item::as_str) == Some(id.as_str()))
                .ok_or_else(|| invalid(format!("marker '{id}' not found")))?;
            Ok((String::new(), table))
        }
    }
}

fn rules_for(target: &TimelineFieldTarget, track_type: &str) -> Vec<FieldRule> {
    match target {
        TimelineFieldTarget::Track { .. } => track_rules(track_type),
        TimelineFieldTarget::Clip { .. } => clip_rules(track_type),
        TimelineFieldTarget::Marker { .. } => MARKER_FIELDS.to_vec(),
    }
}

fn set_field(
    document: &mut toml_edit::DocumentMut,
    asset: &str,
    target: &TimelineFieldTarget,
    key: &str,
    text: &str,
) -> Result<(), EditorProjectError> {
    let (track_type, table) = locate(document, asset, target)?;
    let rule = find_rule(&rules_for(target, &track_type), key)?;
    if key == "interpolation" {
        let rules = CurveRules {
            kind: track_schema(&track_type).kind,
            limit: clip_local_length(table),
            minimum: 0,
        };
        apply_key_edit(
            table,
            &rules,
            &CurveKeyEdit::Interpolation(text.to_string()),
        )
        .map_err(EditorProjectError::InvalidTimelineEdit)?;
        return Ok(());
    }
    let slot_kind = match rule.kind {
        FieldKind::Slot(kind) => Some(Some(kind)),
        FieldKind::ModeSlot => Some(Some(control_slot_kind(
            table.get("mode").and_then(Item::as_str).unwrap_or_default(),
        ))),
        FieldKind::AnySlot => Some(None),
        _ => None,
    };
    let Some(slot_kind) = slot_kind else {
        write_plain(table, rule, text)?;
        return if key == "mode" {
            retarget_control_slot(document, asset, target)
        } else {
            Ok(())
        };
    };
    let old = string_field(table, key);
    if text.is_empty() {
        if rule.required {
            return Err(invalid(format!("{} must not be empty", rule.label)));
        }
        table.remove(key);
    } else {
        table.insert(key, toml_edit::value(text));
        timeline_ensure_slot(document, text, slot_kind)?;
    }
    match old {
        Some(old) if old != text => timeline_release_slot(document, &old),
        _ => Ok(()),
    }
}

/// A control clip's target must be a slot of the kind its mode drives. When the
/// new mode needs another kind, the clip moves to a slot of that kind.
fn retarget_control_slot(
    document: &mut toml_edit::DocumentMut,
    asset: &str,
    target: &TimelineFieldTarget,
) -> Result<(), EditorProjectError> {
    let (_, table) = locate(document, asset, target)?;
    let kind = control_slot_kind(table.get("mode").and_then(Item::as_str).unwrap_or_default());
    let Some(binding) = string_field(table, "binding") else {
        return Ok(());
    };
    let slot_kind = |id: &str| {
        let slots = document
            .get("bindings")
            .and_then(Item::as_array_of_tables)?;
        let slot = slots
            .iter()
            .find(|slot| slot.get("id").and_then(Item::as_str) == Some(id))?;
        string_field(slot, "kind")
    };
    if slot_kind(&binding).as_deref() == Some(kind) {
        return Ok(());
    }
    // A slot moved for an earlier mode is named after the one it left, so cycling
    // through the modes comes back to where it started.
    let base = ["entity", "asset", "timecontrol"]
        .iter()
        .find_map(|moved| binding.strip_suffix(&format!("-{moved}")))
        .unwrap_or(&binding);
    let moved = match slot_kind(base).as_deref() == Some(kind) {
        true => base.to_owned(),
        false => format!("{base}-{}", kind.to_lowercase()),
    };
    let (_, table) = locate(document, asset, target)?;
    table.insert("binding", toml_edit::value(moved.as_str()));
    timeline_ensure_slot(document, &moved, Some(kind))?;
    timeline_release_slot(document, &binding)
}

/// Set one field of a track, clip or marker. A blank value removes an optional
/// field and is refused for a required one.
pub fn timeline_set_field(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    target: &TimelineFieldTarget,
    key: &str,
    value: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let asset = asset_id.to_string();
    let text = value.trim();
    edit_timeline_document_journaled(
        service,
        state,
        asset_id,
        format!("Edit timeline field {key}"),
        |document| set_field(document, &asset, target, key, text),
    )
}

/// The scene nodes a binding can name, by what they can drive.
#[derive(Clone, Debug, Default)]
pub(in crate::project) struct TimelineSceneNodes {
    pub d2: Vec<String>,
    pub d3: Vec<String>,
    pub all: Vec<String>,
}

impl TimelineSceneNodes {
    fn of(&self, target: TrackTarget) -> &[String] {
        match target {
            TrackTarget::Nodes2D => &self.d2,
            TrackTarget::Nodes3D => &self.d3,
            TrackTarget::AnyNode => &self.all,
        }
    }
}

/// The document's slots and the scene's nodes, as a field's choices.
pub(in crate::project) struct TimelineChoices<'a> {
    pub slots: Vec<(String, String)>,
    pub nodes: &'a TimelineSceneNodes,
}

impl TimelineChoices<'_> {
    fn slot_choices(&self, kind: Option<&str>, nodes: &[String], optional: bool) -> Vec<String> {
        let mut choices = Vec::new();
        if optional {
            choices.push(String::new());
        }
        let mut seen = BTreeSet::new();
        let slots = self
            .slots
            .iter()
            .filter(|(_, slot_kind)| kind.is_none_or(|kind| kind == slot_kind))
            .map(|(id, _)| id);
        for id in slots.chain(nodes) {
            if seen.insert(id.clone()) {
                choices.push(id.clone());
            }
        }
        choices
    }
}

fn field_text(value: Option<&acacia_binary::Value>, absent: &str) -> String {
    let Some(value) = value else {
        return absent.to_string();
    };
    if let Some(text) = value.as_str() {
        return text.to_string();
    }
    if let Some(flag) = value.as_bool() {
        return flag.to_string();
    }
    if let Some(table) = value.as_table() {
        let parts: Vec<String> = table
            .iter()
            .map(|(key, value)| format!("{key}={}", value.as_str().unwrap_or_default()))
            .collect();
        return parts.join("; ");
    }
    timeline_number_f64(Some(value)).to_string()
}

fn field_views(
    rules: &[FieldRule],
    table: &acacia_binary::Table,
    target: TrackTarget,
    choices: &TimelineChoices,
) -> Vec<TimelineFieldView> {
    rules
        .iter()
        .map(|rule| {
            let value = field_text(table.get(rule.key), rule.absent);
            let nodes = choices.nodes.of(target);
            let list = match rule.kind {
                FieldKind::Choice(list) | FieldKind::Suggest(list) => {
                    list.iter().map(ToString::to_string).collect()
                }
                FieldKind::Flag => vec!["false".to_string(), "true".to_string()],
                FieldKind::Slot("Entity") => choices.slot_choices(Some("Entity"), nodes, false),
                FieldKind::Slot(kind) => choices.slot_choices(Some(kind), &[], false),
                FieldKind::ModeSlot => {
                    let mode = table.get("mode").and_then(acacia_binary::Value::as_str);
                    let kind = control_slot_kind(mode.unwrap_or_default());
                    let nodes = if kind == "Entity" { nodes } else { &[] };
                    choices.slot_choices(Some(kind), nodes, false)
                }
                FieldKind::AnySlot => choices.slot_choices(None, nodes, !rule.required),
                _ => Vec::new(),
            };
            TimelineFieldView {
                key: rule.key.to_string(),
                label: rule.label.to_string(),
                value,
                choices: list,
            }
        })
        .collect()
}

pub(super) fn track_field_views(
    track_type: &str,
    track: &acacia_binary::Table,
    choices: &TimelineChoices,
) -> Vec<TimelineFieldView> {
    let target = track_schema(track_type).target;
    field_views(&track_rules(track_type), track, target, choices)
}

/// A discrete clip only steps, so that is the one mode it offers.
pub(super) fn clip_field_views(
    track_type: &str,
    clip: &acacia_binary::Table,
    discrete: bool,
    choices: &TimelineChoices,
) -> Vec<TimelineFieldView> {
    let target = track_schema(track_type).target;
    let mut fields = field_views(&clip_rules(track_type), clip, target, choices);
    if discrete && let Some(field) = fields.iter_mut().find(|field| field.key == "interpolation") {
        field.value = "Step".to_string();
        field.choices = vec!["Step".to_string()];
    }
    fields
}

/// A clip's keys in time order, and whether their value can only step.
pub(super) fn clip_key_views(clip: &acacia_binary::Table) -> (Vec<TimelineKeyView>, bool) {
    let mut keys: Vec<(f64, Option<&acacia_binary::Value>)> = clip
        .get("keyframes")
        .and_then(acacia_binary::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(acacia_binary::Value::as_table)
        .map(|key| (timeline_number_f64(key.get("time")), key.get("value")))
        .collect();
    keys.sort_by(|a, b| a.0.total_cmp(&b.0));
    let discrete = keys.first().and_then(|key| key.1).is_some_and(|value| {
        value.as_bool().is_some() || value.as_integer().is_some() || value.as_str().is_some()
    });
    let keys = keys
        .into_iter()
        .map(|(time, value)| TimelineKeyView {
            time,
            value: key_value_text(value),
        })
        .collect();
    (keys, discrete)
}

pub(super) fn marker_views(
    table: &acacia_binary::Table,
    choices: &TimelineChoices,
) -> Vec<TimelineMarkerView> {
    table
        .get("markers")
        .and_then(acacia_binary::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(acacia_binary::Value::as_table)
        .map(|marker| TimelineMarkerView {
            id: field_text(marker.get("id"), ""),
            type_name: field_text(marker.get("type"), ""),
            time: timeline_number_f64(marker.get("time")),
            fields: field_views(MARKER_FIELDS, marker, TrackTarget::AnyNode, choices),
        })
        .collect()
}

/// A timeline's binding slots, as `(id, kind)`.
pub(super) fn slot_views(table: &acacia_binary::Table) -> Vec<(String, String)> {
    table
        .get("bindings")
        .and_then(acacia_binary::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(acacia_binary::Value::as_table)
        .map(|slot| {
            (
                field_text(slot.get("id"), ""),
                field_text(slot.get("kind"), ""),
            )
        })
        .collect()
}
