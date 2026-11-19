use std::path::Path;

use crate::state::{
    AnimationKeyView, AnimationLaneView, AnimationPanelView, AssetEntry, EditorState,
    InspectorField, Node,
};

#[path = "sprite_view.rs"]
mod sprite_view;
use sprite_view::{selected_sprite_animation_clip_view, sprite_animation_clip_inspector_fields};

use super::super::curve_keys::{key_value_text, trim_float};
use super::super::paths::open_project_dir_from_state;
use super::super::{
    ANIMATION_CLIP_3D_DATA_TYPE, SPRITE_ANIMATION_CLIP_DATA_TYPE, read_data_document,
};

pub(in crate::project) fn animation_clip_inspector_fields(
    project_dir: &Path,
    registry_path: &str,
) -> Vec<InspectorField> {
    let Some((type_header, table)) = read_data_document(project_dir, registry_path) else {
        return Vec::new();
    };
    match type_header.as_str() {
        SPRITE_ANIMATION_CLIP_DATA_TYPE => sprite_animation_clip_inspector_fields(&table),
        ANIMATION_CLIP_3D_DATA_TYPE => animation_clip3d_inspector_fields(&table),
        _ => Vec::new(),
    }
}

fn animation_clip3d_inspector_fields(table: &acacia_binary::Table) -> Vec<InspectorField> {
    let bone_tracks = table
        .get("tracks")
        .and_then(acacia_binary::Value::as_array)
        .map_or(0, Vec::len);
    let morph_tracks = table
        .get("morph_tracks")
        .and_then(acacia_binary::Value::as_array)
        .map_or(0, Vec::len);
    vec![
        InspectorField::new("Animation Clip", "Status", "Editable animation clip"),
        InspectorField::new(
            "Animation Clip",
            "Schema",
            toml_string_or_empty(table, "schema"),
        ),
        InspectorField::new(
            "Animation Clip",
            "Name",
            toml_string_or_empty(table, "name"),
        ),
        InspectorField::new(
            "Animation Clip",
            "Duration",
            format_seconds(timeline_number_f64(table.get("duration"))),
        ),
        InspectorField::new(
            "Animation Clip",
            "Sample Rate",
            format!(
                "{} Hz",
                trim_float(timeline_number_f64(table.get("sample_rate")))
            ),
        ),
        InspectorField::new(
            "Animation Clip",
            "Loop Mode",
            toml_string_or_empty(table, "loop_mode"),
        ),
        InspectorField::new(
            "Animation Clip",
            "Skeleton",
            toml_scalar_string(table.get("skeleton")),
        ),
        InspectorField::new("Animation Clip", "Bone Tracks", bone_tracks.to_string()),
        InspectorField::new("Animation Clip", "Morph Tracks", morph_tracks.to_string()),
    ]
}

fn toml_string_or_empty(table: &acacia_binary::Table, key: &str) -> String {
    table
        .get(key)
        .and_then(acacia_binary::Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn toml_scalar_string(value: Option<&acacia_binary::Value>) -> String {
    match value {
        Some(acacia_binary::Value::String(value)) => value.clone(),
        Some(acacia_binary::Value::Integer(value)) => value.to_string(),
        Some(acacia_binary::Value::Float(value)) => trim_float(*value),
        Some(acacia_binary::Value::Boolean(value)) => value.to_string(),
        _ => String::new(),
    }
}

fn format_seconds(value: f64) -> String {
    format!("{} s", trim_float(value))
}

fn timeline_number_f64(value: Option<&acacia_binary::Value>) -> f64 {
    value
        .and_then(acacia_binary::Value::as_float)
        .or_else(|| {
            value
                .and_then(acacia_binary::Value::as_integer)
                .map(|v| v as f64)
        })
        .unwrap_or(0.0)
}

/// `f32` view of [`timeline_number_f64`], for the panel's lane layout (Slint
/// `float` is 32-bit). The inspector formats from the `f64` so the displayed
/// duration always matches the value authored on disk.
pub(super) fn timeline_number(value: Option<&acacia_binary::Value>) -> f32 {
    timeline_number_f64(value) as f32
}

fn animation_clip3d_curve_keys(
    curve: Option<&acacia_binary::Table>,
    lane_index: usize,
    source_prefix: &str,
) -> Vec<AnimationKeyView> {
    let Some(curve) = curve else {
        return Vec::new();
    };
    let Some(keyframes) = curve
        .get("keyframes")
        .and_then(acacia_binary::Value::as_array)
    else {
        return Vec::new();
    };
    let mut parsed = keyframes
        .iter()
        .enumerate()
        .filter_map(|(source_index, keyframe)| {
            let keyframe = keyframe.as_table()?;
            Some((
                source_index,
                timeline_number(keyframe.get("time")),
                key_value_text(keyframe.get("value")),
            ))
        })
        .collect::<Vec<_>>();
    parsed.sort_by(|left, right| left.1.total_cmp(&right.1));

    parsed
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
                source: format!("{source_prefix}.keyframes[{source_index}]"),
                time: *time,
                duration: (next_time - *time).max(0.0),
                problem: String::new(),
                sprite_asset: String::new(),
            }
        })
        .collect()
}

fn animation_clip3d_push_curve_lane(
    lanes: &mut Vec<AnimationLaneView>,
    id: String,
    group: String,
    name: String,
    value_kind: String,
    curve: Option<&acacia_binary::Table>,
    source_prefix: String,
) {
    let lane_index = lanes.len();
    let keys = animation_clip3d_curve_keys(curve, lane_index, &source_prefix);
    lanes.push(AnimationLaneView {
        index: lane_index,
        id,
        group,
        name,
        value_kind,
        summary: format!("{} keys", keys.len()),
        interpolation: curve
            .and_then(|curve| curve.get("interpolation"))
            .and_then(|mode| match mode {
                acacia_binary::Value::String(mode) => Some(mode.clone()),
                _ => None,
            })
            .unwrap_or_else(|| "Linear".to_string()),
        keys,
    });
}

fn animation_clip3d_lanes(table: &acacia_binary::Table) -> Vec<AnimationLaneView> {
    let mut lanes = Vec::new();

    if let Some(tracks) = table.get("tracks").and_then(acacia_binary::Value::as_array) {
        for (track_index, track) in tracks.iter().enumerate() {
            let Some(track) = track.as_table() else {
                continue;
            };
            let bone_index = track
                .get("bone_index")
                .and_then(acacia_binary::Value::as_integer)
                .unwrap_or(track_index as i64);
            let group = format!("Bone {bone_index}");
            for (field, label, kind) in [
                ("translations", "Translation", "Vec3Curve"),
                ("rotations", "Rotation", "QuatCurve"),
                ("scales", "Scale", "Vec3Curve"),
            ] {
                animation_clip3d_push_curve_lane(
                    &mut lanes,
                    format!("bone-{bone_index}-{field}"),
                    group.clone(),
                    label.to_string(),
                    kind.to_string(),
                    track.get(field).and_then(acacia_binary::Value::as_table),
                    format!("tracks[{track_index}].{field}"),
                );
            }
        }
    }

    if let Some(morph_tracks) = table
        .get("morph_tracks")
        .and_then(acacia_binary::Value::as_array)
    {
        for (track_index, track) in morph_tracks.iter().enumerate() {
            let Some(track) = track.as_table() else {
                continue;
            };
            let target_name = track
                .get("target_name")
                .and_then(acacia_binary::Value::as_str)
                .unwrap_or("Morph");
            animation_clip3d_push_curve_lane(
                &mut lanes,
                format!("morph-{track_index}-weights"),
                "Morph Targets".to_string(),
                target_name.to_string(),
                "FloatCurve".to_string(),
                track
                    .get("weights")
                    .and_then(acacia_binary::Value::as_table),
                format!("morph_tracks[{track_index}].weights"),
            );
        }
    }

    if let Some(root_motion) = table
        .get("root_motion")
        .and_then(acacia_binary::Value::as_table)
    {
        for (field, label, kind) in [
            ("translations", "Translation", "Vec3Curve"),
            ("rotations", "Rotation", "QuatCurve"),
        ] {
            animation_clip3d_push_curve_lane(
                &mut lanes,
                format!("root-motion-{field}"),
                "Root Motion".to_string(),
                label.to_string(),
                kind.to_string(),
                root_motion
                    .get(field)
                    .and_then(acacia_binary::Value::as_table),
                format!("root_motion.{field}"),
            );
        }
    }

    super::events::push_authored_event_lanes(&mut lanes, table);
    lanes
}

fn selected_animation_clip3d_view(
    asset: &AssetEntry,
    project_dir: &Path,
) -> Option<AnimationPanelView> {
    let (type_header, table) = read_data_document(project_dir, &asset.path)?;
    if type_header != ANIMATION_CLIP_3D_DATA_TYPE {
        return None;
    }
    let bone_tracks = table
        .get("tracks")
        .and_then(acacia_binary::Value::as_array)
        .map_or(0, Vec::len);
    let morph_tracks = table
        .get("morph_tracks")
        .and_then(acacia_binary::Value::as_array)
        .map_or(0, Vec::len);
    let sample_rate = timeline_number(table.get("sample_rate"));
    let duration = timeline_number(table.get("duration"));
    let mut lanes = animation_clip3d_lanes(&table);
    if lanes.is_empty() {
        lanes = vec![
            AnimationLaneView {
                index: 0,
                id: "bone-tracks".to_string(),
                group: "Skeleton".to_string(),
                name: "Bone Tracks".to_string(),
                value_kind: "AnimationTrack3D".to_string(),
                summary: format!("{bone_tracks} tracks"),
                interpolation: String::new(),
                keys: Vec::new(),
            },
            AnimationLaneView {
                index: 1,
                id: "morph-tracks".to_string(),
                group: "Curves".to_string(),
                name: "Morph Tracks".to_string(),
                value_kind: "AnimationCurve3D".to_string(),
                summary: format!("{morph_tracks} tracks"),
                interpolation: String::new(),
                keys: Vec::new(),
            },
        ];
    }
    let key_count = lanes.iter().map(|lane| lane.keys.len()).sum::<usize>();
    Some(AnimationPanelView {
        asset_id: asset.id.clone(),
        asset_name: asset.name.clone(),
        context_label: "Animation Clip3D".to_string(),
        status_label: format!(
            "Editable animation clip · {bone_tracks} bone tracks · {morph_tracks} morph tracks · {key_count} keys · {sample_rate} Hz"
        ),
        clip_kind: ANIMATION_CLIP_3D_DATA_TYPE.to_string(),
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

fn selected_animation_asset_view(
    asset: &AssetEntry,
    assets: &[AssetEntry],
    project_dir: &Path,
) -> Option<AnimationPanelView> {
    selected_sprite_animation_clip_view(asset, assets, project_dir)
        .or_else(|| selected_animation_clip3d_view(asset, project_dir))
}

fn node_label(node: &Node) -> String {
    if node.name.is_empty() {
        node.id.clone()
    } else {
        node.name.clone()
    }
}

fn animator2d_clip_id(node: &Node) -> Option<&str> {
    node.components
        .get("Animator2D")
        .and_then(acacia_binary::Value::as_table)
        .and_then(|component| component.get("Clip"))
        .and_then(acacia_binary::Value::as_str)
        .map(str::trim)
        .filter(|clip| !clip.is_empty())
}

fn animation_node_error_view(
    node: &Node,
    clip_id: impl Into<String>,
    status_label: impl Into<String>,
) -> AnimationPanelView {
    AnimationPanelView {
        asset_id: clip_id.into(),
        asset_name: node_label(node),
        context_label: "Animator2D".to_string(),
        status_label: status_label.into(),
        clip_kind: SPRITE_ANIMATION_CLIP_DATA_TYPE.to_string(),
        editable: false,
        duration: 0.0,
        frame_duration: 0.0,
        sample_rate: 0.0,
        repeat_count: String::new(),
        loop_mode: String::new(),
        direction: String::new(),
        lanes: Vec::new(),
        problems: Vec::new(),
    }
}

fn selected_animation_node_view(
    state: &EditorState,
    project_dir: &Path,
) -> Option<AnimationPanelView> {
    let node = state.selected_node()?;
    let clip_id = animator2d_clip_id(node)?;
    let node_label = node_label(node);
    let Some(asset) = state.assets().iter().find(|asset| asset.id == clip_id) else {
        return Some(animation_node_error_view(
            node,
            clip_id,
            format!("Animator2D clip asset not found: {clip_id}"),
        ));
    };

    let Some(mut view) = selected_sprite_animation_clip_view(asset, state.assets(), project_dir)
    else {
        return Some(animation_node_error_view(
            node,
            asset.id.clone(),
            format!("Animator2D clip is not SpriteAnimationClip: {}", asset.path),
        ));
    };

    let key_count = view.lanes.iter().map(|lane| lane.keys.len()).sum::<usize>();
    view.context_label = format!("Animator2D: {node_label}");
    view.status_label = format!("Node-bound sprite clip · {key_count} keys");
    view.editable = false;
    Some(view)
}

/// Parse the active selection into an [`AnimationPanelView`]. Direct
/// `SpriteAnimationClip`/`AnimationClip3D` asset selection opens the clip asset;
/// selected world nodes with an explicit `Animator2D.Clip` binding open the
/// bound `SpriteAnimationClip` in node context.
pub(crate) fn selected_animation_view(state: &EditorState) -> Option<AnimationPanelView> {
    let project_dir = open_project_dir_from_state(state).ok()?;
    state
        .selected_asset()
        .and_then(|asset| selected_animation_asset_view(asset, state.assets(), &project_dir))
        .or_else(|| selected_animation_node_view(state, &project_dir))
}
