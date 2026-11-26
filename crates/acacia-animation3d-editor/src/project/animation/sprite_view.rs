//! The sprite clip half of the Animation panel: its frames as lane keys, and what
//! would keep each one from importing or playing. The diagnostics name what the
//! importer refuses, so a clip reads as broken before anything tries to load it.

use std::path::Path;

use acacia_editor::state::{
    AnimationKeyView, AnimationLaneView, AnimationPanelView, AssetEntry, AssetLifecycleState,
    InspectorField,
};

use super::super::SPRITE_CLIP_DIRECTIONS;
use super::{
    SPRITE_ANIMATION_CLIP_DATA_TYPE, format_seconds, read_data_document, timeline_number_f64,
    toml_scalar_string, toml_string_or_empty,
};

const SPRITE_ASSET_KIND: &str = "acacia.render2d.sprite";

pub(super) fn sprite_animation_clip_inspector_fields(
    table: &acacia_binary::Table,
) -> Vec<InspectorField> {
    let frames = table
        .get("frames")
        .and_then(acacia_binary::Value::as_array)
        .cloned()
        .unwrap_or_default();
    let frame_duration = sprite_animation_clip_uniform_frame_duration(&frames);
    let duration = sprite_animation_clip_duration(&frames);
    let frame_timing = if frame_duration > 0.0 {
        format_seconds(frame_duration)
    } else {
        "Per frame".to_string()
    };
    let mut rows = vec![
        InspectorField::new("Animation Clip", "Status", "Sprite clip"),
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
        InspectorField::new("Animation Clip", "Frame Duration", frame_timing),
        InspectorField::new("Animation Clip", "Frames", frames.len().to_string()),
        InspectorField::new("Animation Clip", "Duration", format_seconds(duration)),
        InspectorField::new(
            "Animation Clip",
            "Repeat Count",
            toml_scalar_string(table.get("repeat_count")),
        ),
        InspectorField::new(
            "Animation Clip",
            "Direction",
            toml_string_or_empty(table, "direction"),
        ),
    ];
    for (index, frame) in frames.iter().enumerate() {
        let Some(frame) = frame.as_table() else {
            continue;
        };
        let sprite = frame
            .get("sprite")
            .and_then(acacia_binary::Value::as_str)
            .unwrap_or_default();
        let duration = format_seconds(sprite_animation_clip_frame_duration(frame));
        rows.push(InspectorField::new(
            "Animation Clip",
            format!("Frame {index}"),
            format!("{sprite} ({duration})"),
        ));
    }
    rows
}

pub(super) fn selected_sprite_animation_clip_view(
    asset: &AssetEntry,
    assets: &[AssetEntry],
    project_dir: &Path,
) -> Option<AnimationPanelView> {
    let (type_header, table) = read_data_document(project_dir, &asset.path)?;
    if type_header != SPRITE_ANIMATION_CLIP_DATA_TYPE {
        return None;
    }
    let frames = table
        .get("frames")
        .and_then(acacia_binary::Value::as_array)
        .cloned()
        .unwrap_or_default();
    let frame_duration = sprite_animation_clip_uniform_frame_duration(&frames);
    let duration = sprite_animation_clip_duration(&frames) as f32;
    let mut start = 0.0_f32;
    let keys = frames
        .iter()
        .enumerate()
        .filter_map(|(index, frame)| {
            let frame = frame.as_table()?;
            let duration = sprite_animation_clip_frame_duration(frame) as f32;
            let source = frame
                .get("sprite")
                .and_then(acacia_binary::Value::as_str)
                .unwrap_or_default()
                .to_string();
            let sprite = frame_sprite(&source, assets);
            let problem = match &sprite {
                Err(problem) => problem.clone(),
                Ok(_) if duration <= 0.0 => "has no positive duration".to_string(),
                Ok(_) => String::new(),
            };
            let key = AnimationKeyView {
                index,
                lane_index: 0,
                label: format!("Frame {index}"),
                value: animation_sprite_value_label(&source),
                source,
                time: start,
                duration,
                problem,
                sprite_asset: sprite.map_or_else(|_| String::new(), |asset| asset.id.clone()),
            };
            start += duration;
            Some(key)
        })
        .collect::<Vec<_>>();
    let repeat_count = toml_scalar_string(table.get("repeat_count"));
    let direction = toml_string_or_empty(&table, "direction");
    let problems = clip_problems(&keys, &repeat_count, &direction);
    let lanes = vec![AnimationLaneView {
        index: 0,
        id: "sprite".to_string(),
        group: "SpriteRenderer".to_string(),
        name: "Sprite".to_string(),
        value_kind: "AssetRef<Sprite>".to_string(),
        summary: format!("{} sprite keys", keys.len()),
        interpolation: String::new(),
        keys,
    }];
    let key_count = lanes.iter().map(|lane| lane.keys.len()).sum::<usize>();
    Some(AnimationPanelView {
        asset_id: asset.id.clone(),
        asset_name: asset.name.clone(),
        context_label: "Sprite Animation Clip".to_string(),
        status_label: format!("Editable sprite clip · {key_count} keys"),
        clip_kind: SPRITE_ANIMATION_CLIP_DATA_TYPE.to_string(),
        editable: true,
        duration,
        frame_duration: frame_duration as f32,
        sample_rate: if frame_duration > 0.0 {
            (1.0 / frame_duration) as f32
        } else {
            0.0
        },
        repeat_count,
        loop_mode: String::new(),
        direction,
        lanes,
        problems,
    })
}

/// The sprite asset a frame references, the two ways the importer resolves one:
/// its id, or its `project://` key. A reference with no scheme resolves to nothing
/// there either, so it reads as missing here.
fn frame_sprite<'a>(source: &str, assets: &'a [AssetEntry]) -> Result<&'a AssetEntry, String> {
    if source.trim().is_empty() {
        return Err("has no sprite".to_string());
    }
    let path = source.strip_prefix("project://");
    let Some(asset) = assets
        .iter()
        .find(|asset| asset.id == source || path == Some(asset.path.as_str()))
    else {
        return Err(format!("references missing sprite {source}"));
    };
    if asset.kind != SPRITE_ASSET_KIND {
        return Err(format!("references {}, which is not a sprite", asset.path));
    }
    if asset.lifecycle_state == AssetLifecycleState::SourceMissing {
        return Err(format!(
            "references {}, whose source file is missing",
            asset.path
        ));
    }
    Ok(asset)
}

fn clip_problems(keys: &[AnimationKeyView], repeat_count: &str, direction: &str) -> Vec<String> {
    let mut problems = keys
        .iter()
        .filter(|key| !key.problem.is_empty())
        .map(|key| format!("{} {}", key.label, key.problem))
        .collect::<Vec<_>>();
    if keys.is_empty() {
        problems.push("The clip has no frames".to_string());
    }
    if repeat_count.parse::<u32>().is_err() {
        problems.push(format!("Repeat count {repeat_count:?} is not a count"));
    }
    if !SPRITE_CLIP_DIRECTIONS.contains(&direction) {
        problems.push(format!("Direction {direction:?} is not a direction"));
    }
    problems
}

fn sprite_animation_clip_frame_duration(frame: &acacia_binary::Table) -> f64 {
    timeline_number_f64(frame.get("duration")).max(0.0)
}

fn sprite_animation_clip_uniform_frame_duration(frames: &[acacia_binary::Value]) -> f64 {
    let Some(first) = frames
        .first()
        .and_then(acacia_binary::Value::as_table)
        .map(sprite_animation_clip_frame_duration)
    else {
        return 0.0;
    };
    if frames
        .iter()
        .all(|frame| frame.as_table().map(sprite_animation_clip_frame_duration) == Some(first))
    {
        first
    } else {
        0.0
    }
}

fn sprite_animation_clip_duration(frames: &[acacia_binary::Value]) -> f64 {
    frames
        .iter()
        .filter_map(acacia_binary::Value::as_table)
        .map(sprite_animation_clip_frame_duration)
        .sum()
}

fn animation_sprite_value_label(source: &str) -> String {
    source
        .rsplit_once("#sprite/")
        .map(|(_, name)| name)
        .or_else(|| source.rsplit('/').next())
        .unwrap_or(source)
        .to_string()
}
