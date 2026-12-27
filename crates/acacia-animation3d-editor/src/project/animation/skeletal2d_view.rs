use std::path::Path;

use acacia_editor::project::{key_value_text, read_data_document, timeline_number, timeline_number_f64};
use acacia_editor::state::{
    AnimationKeyView, AnimationLaneView, AnimationPanelView, AssetEntry, EditorState, InspectorField, Node,
};

use super::{format_seconds, node_label, toml_scalar_string, toml_string_or_empty};
use crate::project::ANIMATION_CLIP_2D_DATA_TYPE;

pub(super) fn animation_clip2d_inspector_fields(table: &acacia_binary::Table) -> Vec<InspectorField> {
    let timelines = table.get("timelines").and_then(acacia_binary::Value::as_array);
    let timeline_count = timelines.map_or(0, Vec::len);
    let deform_count = timelines.map_or(0, |items| {
        items
            .iter()
            .filter(|item| {
                item.as_table()
                    .and_then(|entry| entry.get("kind"))
                    .and_then(acacia_binary::Value::as_str)
                    == Some("deform")
            })
            .count()
    });
    vec![
        InspectorField::new("Animation Clip", "Status", "Editable 2D skeletal clip"),
        InspectorField::new("Animation Clip", "Schema", toml_string_or_empty(table, "schema")),
        InspectorField::new("Animation Clip", "Name", toml_string_or_empty(table, "name")),
        InspectorField::new(
            "Animation Clip",
            "Duration",
            format_seconds(timeline_number_f64(table.get("duration"))),
        ),
        InspectorField::new("Animation Clip", "Skeleton", toml_scalar_string(table.get("skeleton"))),
        InspectorField::new("Animation Clip", "Timelines", timeline_count.to_string()),
        InspectorField::new("Animation Clip", "Deform Timelines", deform_count.to_string()),
    ]
}

fn timeline_2d_group(timeline: &acacia_binary::Table) -> String {
    if let Some(bone) = timeline.get("bone").and_then(acacia_binary::Value::as_integer) {
        return format!("Bone {bone}");
    }
    if let Some(slot) = timeline.get("slot").and_then(acacia_binary::Value::as_integer) {
        if let Some(attachment) = timeline.get("attachment").and_then(acacia_binary::Value::as_str) {
            return format!("Slot {slot} ({attachment})");
        }
        return format!("Slot {slot}");
    }
    if let Some(constraint) = timeline.get("constraint").and_then(acacia_binary::Value::as_integer) {
        return format!("Constraint {constraint}");
    }
    "Skeleton 2D".to_string()
}

fn timeline_2d_key_value_text(key_table: &acacia_binary::Table) -> String {
    if let Some(values) = key_table.get("values") {
        return key_value_text(Some(values));
    }
    if let Some(deltas) = key_table.get("deltas").and_then(acacia_binary::Value::as_array) {
        return format!("{} deltas", deltas.len());
    }
    if let Some(attachment) = key_table.get("attachment") {
        return key_value_text(Some(attachment));
    }
    if let Some(offsets) = key_table.get("offsets") {
        return key_value_text(Some(offsets));
    }
    key_value_text(key_table.get("value"))
}

fn timeline_2d_interpolation(kind: &str, keys: Option<&Vec<acacia_binary::Value>>) -> String {
    let discrete = matches!(
        kind,
        "slot_attachment" | "draw_order" | "bone_inherit" | "sequence" | "physics_reset"
    );
    if discrete {
        return "Stepped".to_string();
    }
    if let Some(keys) = keys {
        let has_bezier = keys.iter().any(|entry| {
            entry
                .as_table()
                .and_then(|t| t.get("curve"))
                .and_then(acacia_binary::Value::as_array)
                .is_some()
        });
        if has_bezier {
            return "Bezier".to_string();
        }
        let all_stepped = !keys.is_empty()
            && keys.iter().all(|entry| {
                entry
                    .as_table()
                    .and_then(|t| t.get("stepped"))
                    .and_then(acacia_binary::Value::as_bool)
                    == Some(true)
            });
        if all_stepped {
            return "Stepped".to_string();
        }
    }
    "Linear".to_string()
}

fn animation_clip2d_lanes(table: &acacia_binary::Table) -> Vec<AnimationLaneView> {
    let mut lanes = Vec::new();
    if let Some(timelines) = table.get("timelines").and_then(acacia_binary::Value::as_array) {
        for (timeline_index, entry) in timelines.iter().enumerate() {
            let Some(timeline) = entry.as_table() else {
                continue;
            };
            let kind = timeline
                .get("kind")
                .and_then(acacia_binary::Value::as_str)
                .unwrap_or("unknown");
            let raw_keys = timeline.get("keys").and_then(acacia_binary::Value::as_array);
            let interpolation = timeline_2d_interpolation(kind, raw_keys);
            let lane_index = lanes.len();
            let mut parsed = raw_keys
                .into_iter()
                .flatten()
                .enumerate()
                .filter_map(|(source_index, key_entry)| {
                    let key_table = key_entry.as_table()?;
                    Some((
                        source_index,
                        timeline_number(key_table.get("time")),
                        timeline_2d_key_value_text(key_table),
                    ))
                })
                .collect::<Vec<_>>();
            parsed.sort_by(|left, right| left.1.total_cmp(&right.1));
            let keys: Vec<AnimationKeyView> = parsed
                .iter()
                .enumerate()
                .map(|(index, (source_index, time, value))| {
                    let next_time = parsed
                        .get(index + 1)
                        .map(|(_, next_time, _)| *next_time)
                        .unwrap_or(*time);
                    AnimationKeyView {
                        index,
                        lane_index,
                        label: format!("Key {index}"),
                        value: value.clone(),
                        source: format!("timelines[{timeline_index}].keys[{source_index}]"),
                        time: *time,
                        duration: (next_time - *time).max(0.0),
                        problem: String::new(),
                        sprite_asset: String::new(),
                    }
                })
                .collect();
            lanes.push(AnimationLaneView {
                index: lane_index,
                id: format!("timeline-{timeline_index}-{kind}"),
                group: timeline_2d_group(timeline),
                name: kind.to_string(),
                value_kind: format!("Timeline2D::{kind}"),
                summary: format!("{} keys", keys.len()),
                interpolation,
                keys,
            });
        }
    }
    super::super::events::push_authored_event_lanes(&mut lanes, table);
    lanes
}

pub(super) fn selected_animation_clip2d_view(asset: &AssetEntry, project_dir: &Path) -> Option<AnimationPanelView> {
    let (type_header, table) = read_data_document(project_dir, &asset.path)?;
    if type_header != ANIMATION_CLIP_2D_DATA_TYPE {
        return None;
    }
    let timelines = table.get("timelines").and_then(acacia_binary::Value::as_array);
    let timeline_count = timelines.map_or(0, Vec::len);
    let deform_count = timelines.map_or(0, |items| {
        items
            .iter()
            .filter(|item| {
                item.as_table()
                    .and_then(|entry| entry.get("kind"))
                    .and_then(acacia_binary::Value::as_str)
                    == Some("deform")
            })
            .count()
    });
    let duration = timeline_number(table.get("duration"));
    let sample_rate = timeline_number(table.get("sample_rate"));
    let mut lanes = animation_clip2d_lanes(&table);
    if lanes.is_empty() {
        lanes.push(AnimationLaneView {
            index: 0,
            id: "timelines-2d".to_string(),
            group: "Skeleton 2D".to_string(),
            name: "Timelines".to_string(),
            value_kind: "Timeline2D".to_string(),
            summary: format!("{timeline_count} timelines"),
            interpolation: String::new(),
            keys: Vec::new(),
        });
    }
    let key_count = lanes.iter().map(|lane| lane.keys.len()).sum::<usize>();
    Some(AnimationPanelView {
        asset_id: asset.id.clone(),
        asset_name: asset.name.clone(),
        context_label: "Animation Clip2D".to_string(),
        status_label: format!(
            "Editable 2D skeletal clip · {timeline_count} timelines · \
             {deform_count} deform timelines · {key_count} keys"
        ),
        clip_kind: ANIMATION_CLIP_2D_DATA_TYPE.to_string(),
        editable: true,
        duration,
        frame_duration: 0.0,
        sample_rate,
        repeat_count: String::new(),
        loop_mode: toml_string_or_empty(&table, "loop_mode"),
        direction: String::new(),
        lanes,
        problems: Vec::new(),
    })
}

fn skeletal_animator2d_clip_id(node: &Node) -> Option<&str> {
    node.components
        .get("Animator2D")
        .and_then(acacia_binary::Value::as_table)
        .and_then(|component| component.get("Clip"))
        .and_then(acacia_binary::Value::as_str)
        .map(str::trim)
        .filter(|clip| !clip.is_empty())
}

pub(super) fn selected_skeletal_2d_node_view(state: &EditorState, project_dir: &Path) -> Option<AnimationPanelView> {
    let node = state.selected_node()?;
    let clip_id = skeletal_animator2d_clip_id(node)?;
    let label = node_label(node);
    let Some(asset) = state.assets().iter().find(|asset| asset.id == clip_id) else {
        return Some(AnimationPanelView {
            asset_id: clip_id.to_string(),
            asset_name: label,
            context_label: "Animator2D".to_string(),
            status_label: format!("Animator2D clip asset not found: {clip_id}"),
            clip_kind: ANIMATION_CLIP_2D_DATA_TYPE.to_string(),
            editable: false,
            duration: 0.0,
            frame_duration: 0.0,
            sample_rate: 0.0,
            repeat_count: String::new(),
            loop_mode: String::new(),
            direction: String::new(),
            lanes: Vec::new(),
            problems: Vec::new(),
        });
    };
    let Some(mut view) = selected_animation_clip2d_view(asset, project_dir) else {
        return Some(AnimationPanelView {
            asset_id: asset.id.clone(),
            asset_name: label,
            context_label: "Animator2D".to_string(),
            status_label: format!("Animator2D clip is not AnimationClip2D: {}", asset.path),
            clip_kind: ANIMATION_CLIP_2D_DATA_TYPE.to_string(),
            editable: false,
            duration: 0.0,
            frame_duration: 0.0,
            sample_rate: 0.0,
            repeat_count: String::new(),
            loop_mode: String::new(),
            direction: String::new(),
            lanes: Vec::new(),
            problems: Vec::new(),
        });
    };
    let key_count = view.lanes.iter().map(|lane| lane.keys.len()).sum::<usize>();
    view.context_label = format!("Animator2D: {label}");
    view.status_label = format!("Node-bound 2D skeletal clip · {key_count} keys");
    view.editable = false;
    Some(view)
}
