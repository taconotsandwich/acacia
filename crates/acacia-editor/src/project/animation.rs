use std::path::Path;

use crate::state::{
    AnimationKeyView, AnimationLaneView, AnimationPanelView, AssetEntry, EditorState,
    InspectorField, Node,
};

use super::asset_field_edit::read_data_type_header;
use super::paths::{
    open_project_dir_from_state, parse_asset_id, source_path_from_registry_path,
    write_project_file_atomically,
};
use super::{
    asset_entries_from_registry, import_project_file, load_asset_registry, normalize_asset_stem,
    read_asset_registry, read_data_document, resolve_asset_source_file, AssetFileRewrite,
    AssetFilesystemOperation, AssetLifecycleScan, EditorProjectError, ProjectImportOptions,
    ANIMATION_CLIP_2D_DATA_TYPE, ANIMATION_CLIP_3D_DATA_TYPE,
};

/// Create an empty animation-clip asset at `assets/animations/<name>.acaciadata`
/// and reconcile it into the registry. Returns the project-relative path. The
/// clip starts with no skeleton and no tracks; the Animation window inspects it
/// as an animation-clip context rather than a timeline asset.
#[cfg(feature = "editor-package-acacia-animation")]
pub fn create_animation_clip_asset(
    state: &mut EditorState,
    name: &str,
    duration: f32,
    sample_rate: f32,
) -> Result<String, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let stem = normalize_asset_stem(name)?;
    let relative_path = format!("assets/animations/{stem}.acaciadata");
    let clip_path = project_dir.join(&relative_path);
    if clip_path.exists() {
        return Err(EditorProjectError::AssetPathExists(
            clip_path.display().to_string(),
        ));
    }
    if let Some(parent) = clip_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let source = format!(
        "type = \"AnimationClip3D\"\n\
         schema = \"acacia.animation_clip_3d.v1\"\n\
         duration = {}\n\
         sample_rate = {}\n\
         loop_mode = \"Once\"\n",
        duration.max(0.0),
        sample_rate.max(1.0)
    );
    std::fs::write(&clip_path, source)?;
    state.set_assets(load_asset_registry(&project_dir)?);
    state.report_info(format!("Created animation clip {stem}."), "assets");
    Ok(relative_path)
}

fn animation_positive_value(value: &str, field: &str) -> Result<f64, EditorProjectError> {
    let parsed = value.trim().parse::<f64>().map_err(|err| {
        EditorProjectError::InvalidAnimationClipEdit(format!(
            "{field} must be a finite, positive number: {err}"
        ))
    })?;
    if !parsed.is_finite() || parsed <= 0.0 {
        return Err(EditorProjectError::InvalidAnimationClipEdit(format!(
            "{field} must be a finite, positive number"
        )));
    }
    Ok(parsed)
}

fn animation_clip2d_frames_mut(
    document: &mut toml_edit::DocumentMut,
) -> Result<&mut toml_edit::ArrayOfTables, EditorProjectError> {
    document
        .as_table_mut()
        .get_mut("frames")
        .and_then(toml_edit::Item::as_array_of_tables_mut)
        .ok_or_else(|| {
            EditorProjectError::InvalidAnimationClipEdit(
                "AnimationClip2D.frames must be an array of frame tables".to_string(),
            )
        })
}

fn edit_animation_clip_document_journaled(
    state: &mut EditorState,
    asset_id: &str,
    expected_type: &str,
    label: String,
    validate_reimport: bool,
    mutate: impl FnOnce(&mut toml_edit::DocumentMut) -> Result<(), EditorProjectError>,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let registry = read_asset_registry(&project_dir.join("assets.registry"))?;
    let id = parse_asset_id(asset_id)?;
    let entry = registry
        .lookup(id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;

    let source_path = source_path_from_registry_path(&entry.path);
    let source_file = resolve_asset_source_file(&project_dir, &source_path)?
        .ok_or_else(|| EditorProjectError::NotEditableAnimationClip(asset_id.to_string()))?;
    let extension = source_file
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
        .unwrap_or_default();
    let has_expected_type = read_data_type_header(&source_file)
        .map(|header| header == expected_type)
        .unwrap_or(false);
    if extension != "acaciadata" || !has_expected_type {
        return Err(EditorProjectError::NotEditableAnimationClip(
            asset_id.to_string(),
        ));
    }

    let before_bytes = std::fs::read(&source_file)?;
    let text = String::from_utf8(before_bytes.clone())
        .map_err(|_| EditorProjectError::NotEditableAnimationClip(asset_id.to_string()))?;
    let mut document = text.parse::<toml_edit::DocumentMut>().map_err(|err| {
        EditorProjectError::InvalidAnimationClipEdit(format!(
            "existing {expected_type} is not valid TOML: {err}"
        ))
    })?;

    mutate(&mut document)?;

    let after_bytes = document.to_string().into_bytes();
    let registry_toml = registry.to_toml()?;
    if after_bytes == before_bytes {
        return Ok(AssetFilesystemOperation {
            label,
            project_dir,
            before_registry_toml: registry_toml.clone(),
            after_registry_toml: registry_toml,
            moves: Vec::new(),
            rewrites: Vec::new(),
        });
    }

    write_project_file_atomically(&source_file, &after_bytes)?;
    if validate_reimport {
        if let Err(err) =
            import_project_file(&project_dir, &source_file, ProjectImportOptions::new(true))
        {
            write_project_file_atomically(&source_file, &before_bytes)?;
            let _ =
                import_project_file(&project_dir, &source_file, ProjectImportOptions::new(true));
            return Err(err);
        }
    } else {
        let _ = import_project_file(&project_dir, &source_file, ProjectImportOptions::new(true));
    }
    state.replace_assets_undoable(
        label.clone(),
        asset_entries_from_registry(&project_dir, &registry, AssetLifecycleScan::Fast)?,
    );
    state.report_info(format!("{label}."), "animation");

    Ok(AssetFilesystemOperation {
        label,
        project_dir,
        before_registry_toml: registry_toml.clone(),
        after_registry_toml: registry_toml,
        moves: Vec::new(),
        rewrites: vec![AssetFileRewrite {
            file: source_file.clone(),
            reimport_file: source_file,
            asset_id: id,
            created: false,
            before_bytes,
            after_bytes,
        }],
    })
}

pub(crate) fn animation_clip2d_set_sample_rate(
    state: &mut EditorState,
    asset_id: &str,
    sample_rate: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let sample_rate = animation_positive_value(sample_rate, "sample rate")?;
    let frame_duration = 1.0 / sample_rate;
    edit_animation_clip_document_journaled(
        state,
        asset_id,
        ANIMATION_CLIP_2D_DATA_TYPE,
        format!("Edit animation clip {asset_id}.sample_rate"),
        false,
        move |document| {
            document["frame_duration"] = toml_edit::value(frame_duration);
            Ok(())
        },
    )
}

pub(crate) fn animation_clip3d_set_sample_rate(
    state: &mut EditorState,
    asset_id: &str,
    sample_rate: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let sample_rate = animation_positive_value(sample_rate, "sample rate")?;
    edit_animation_clip_document_journaled(
        state,
        asset_id,
        ANIMATION_CLIP_3D_DATA_TYPE,
        format!("Edit animation clip {asset_id}.sample_rate"),
        true,
        move |document| {
            document["sample_rate"] = toml_edit::value(sample_rate);
            Ok(())
        },
    )
}

pub(crate) fn animation_clip2d_set_key_duration(
    state: &mut EditorState,
    asset_id: &str,
    key_index: usize,
    duration: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let duration = animation_positive_value(duration, "key duration")?;
    edit_animation_clip_document_journaled(
        state,
        asset_id,
        ANIMATION_CLIP_2D_DATA_TYPE,
        format!("Edit animation clip {asset_id}.frames[{key_index}].duration"),
        false,
        move |document| {
            let frames = animation_clip2d_frames_mut(document)?;
            let frame = frames.get_mut(key_index).ok_or_else(|| {
                EditorProjectError::InvalidAnimationClipEdit(format!(
                    "frame index {key_index} is outside the AnimationClip2D frame range"
                ))
            })?;
            frame["duration"] = toml_edit::value(duration);
            Ok(())
        },
    )
}

pub(super) fn animation_clip_inspector_fields(
    project_dir: &Path,
    registry_path: &str,
) -> Vec<InspectorField> {
    let Some((type_header, table)) = read_data_document(project_dir, registry_path) else {
        return Vec::new();
    };
    match type_header.as_str() {
        ANIMATION_CLIP_2D_DATA_TYPE => animation_clip2d_inspector_fields(&table),
        ANIMATION_CLIP_3D_DATA_TYPE => animation_clip3d_inspector_fields(&table),
        _ => Vec::new(),
    }
}

fn animation_clip2d_inspector_fields(table: &toml::Table) -> Vec<InspectorField> {
    let frames = table
        .get("frames")
        .and_then(toml::Value::as_array)
        .cloned()
        .unwrap_or_default();
    let frame_duration = timeline_number_f64(table.get("frame_duration"));
    let duration = animation_clip2d_duration(&frames, frame_duration);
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
        InspectorField::new(
            "Animation Clip",
            "Frame Duration",
            format_seconds(frame_duration),
        ),
        InspectorField::new("Animation Clip", "Frames", frames.len().to_string()),
        InspectorField::new("Animation Clip", "Duration", format_seconds(duration)),
        InspectorField::new(
            "Animation Clip",
            "Loop Mode",
            toml_string_or_empty(table, "loop_mode"),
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
            .and_then(toml::Value::as_str)
            .unwrap_or_default();
        let custom_duration = frame
            .get("duration")
            .map(|value| format!(" ({})", format_seconds(timeline_number_f64(Some(value)))));
        rows.push(InspectorField::new(
            "Animation Clip",
            format!("Frame {index}"),
            format!("{}{}", sprite, custom_duration.unwrap_or_default()),
        ));
    }
    rows
}

fn animation_clip3d_inspector_fields(table: &toml::Table) -> Vec<InspectorField> {
    let bone_tracks = table
        .get("tracks")
        .and_then(toml::Value::as_array)
        .map_or(0, Vec::len);
    let morph_tracks = table
        .get("morph_tracks")
        .and_then(toml::Value::as_array)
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

fn animation_clip2d_duration(frames: &[toml::Value], frame_duration: f64) -> f64 {
    if frames.is_empty() {
        return 0.0;
    }
    frames
        .iter()
        .filter_map(toml::Value::as_table)
        .map(|frame| {
            frame
                .get("duration")
                .map(|value| timeline_number_f64(Some(value)))
                .unwrap_or(frame_duration.max(0.0))
        })
        .sum()
}

fn toml_string_or_empty(table: &toml::Table, key: &str) -> String {
    table
        .get(key)
        .and_then(toml::Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn toml_scalar_string(value: Option<&toml::Value>) -> String {
    match value {
        Some(toml::Value::String(value)) => value.clone(),
        Some(toml::Value::Integer(value)) => value.to_string(),
        Some(toml::Value::Float(value)) => trim_float(*value),
        Some(toml::Value::Boolean(value)) => value.to_string(),
        _ => String::new(),
    }
}

fn format_seconds(value: f64) -> String {
    format!("{} s", trim_float(value))
}

fn trim_float(value: f64) -> String {
    let mut text = format!("{value:.6}");
    while text.contains('.') && text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    if text == "-0" {
        "0".to_string()
    } else {
        text
    }
}

fn timeline_number_f64(value: Option<&toml::Value>) -> f64 {
    value
        .and_then(toml::Value::as_float)
        .or_else(|| value.and_then(toml::Value::as_integer).map(|v| v as f64))
        .unwrap_or(0.0)
}

/// `f32` view of [`timeline_number_f64`], for the panel's lane layout (Slint
/// `float` is 32-bit). The inspector formats from the `f64` so the displayed
/// duration always matches the value authored on disk.
fn timeline_number(value: Option<&toml::Value>) -> f32 {
    timeline_number_f64(value) as f32
}

fn animation_curve_key_value(value: Option<&toml::Value>) -> String {
    match value {
        Some(toml::Value::Array(items)) => {
            let values = items
                .iter()
                .map(|item| match item {
                    toml::Value::Float(value) => trim_float(*value),
                    toml::Value::Integer(value) => value.to_string(),
                    toml::Value::String(value) => value.clone(),
                    toml::Value::Boolean(value) => value.to_string(),
                    _ => String::new(),
                })
                .collect::<Vec<_>>();
            format!("[{}]", values.join(", "))
        }
        Some(toml::Value::Float(value)) => trim_float(*value),
        Some(toml::Value::Integer(value)) => value.to_string(),
        Some(toml::Value::String(value)) => value.clone(),
        Some(toml::Value::Boolean(value)) => value.to_string(),
        _ => String::new(),
    }
}

fn animation_clip3d_curve_keys(
    curve: Option<&toml::Table>,
    lane_index: usize,
    source_prefix: &str,
) -> Vec<AnimationKeyView> {
    let Some(curve) = curve else {
        return Vec::new();
    };
    let Some(keyframes) = curve.get("keyframes").and_then(toml::Value::as_array) else {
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
                animation_curve_key_value(keyframe.get("value")),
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
    curve: Option<&toml::Table>,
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
        keys,
    });
}

fn animation_clip3d_lanes(table: &toml::Table) -> Vec<AnimationLaneView> {
    let mut lanes = Vec::new();

    if let Some(tracks) = table.get("tracks").and_then(toml::Value::as_array) {
        for (track_index, track) in tracks.iter().enumerate() {
            let Some(track) = track.as_table() else {
                continue;
            };
            let bone_index = track
                .get("bone_index")
                .and_then(toml::Value::as_integer)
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
                    track.get(field).and_then(toml::Value::as_table),
                    format!("tracks[{track_index}].{field}"),
                );
            }
        }
    }

    if let Some(morph_tracks) = table.get("morph_tracks").and_then(toml::Value::as_array) {
        for (track_index, track) in morph_tracks.iter().enumerate() {
            let Some(track) = track.as_table() else {
                continue;
            };
            let target_name = track
                .get("target_name")
                .and_then(toml::Value::as_str)
                .unwrap_or("Morph");
            animation_clip3d_push_curve_lane(
                &mut lanes,
                format!("morph-{track_index}-weights"),
                "Morph Targets".to_string(),
                target_name.to_string(),
                "FloatCurve".to_string(),
                track.get("weights").and_then(toml::Value::as_table),
                format!("morph_tracks[{track_index}].weights"),
            );
        }
    }

    if let Some(root_motion) = table.get("root_motion").and_then(toml::Value::as_table) {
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
                root_motion.get(field).and_then(toml::Value::as_table),
                format!("root_motion.{field}"),
            );
        }
    }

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
        .and_then(toml::Value::as_array)
        .map_or(0, Vec::len);
    let morph_tracks = table
        .get("morph_tracks")
        .and_then(toml::Value::as_array)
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
                keys: Vec::new(),
            },
            AnimationLaneView {
                index: 1,
                id: "morph-tracks".to_string(),
                group: "Curves".to_string(),
                name: "Morph Tracks".to_string(),
                value_kind: "AnimationCurve3D".to_string(),
                summary: format!("{morph_tracks} tracks"),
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
        loop_mode: toml_string_or_empty(&table, "loop_mode"),
        direction: String::new(),
        lanes,
    })
}

fn selected_animation_clip2d_view(
    asset: &AssetEntry,
    project_dir: &Path,
) -> Option<AnimationPanelView> {
    let (type_header, table) = read_data_document(project_dir, &asset.path)?;
    if type_header != ANIMATION_CLIP_2D_DATA_TYPE {
        return None;
    }
    let frames = table
        .get("frames")
        .and_then(toml::Value::as_array)
        .cloned()
        .unwrap_or_default();
    let frame_duration = timeline_number_f64(table.get("frame_duration"));
    let duration = animation_clip2d_duration(&frames, frame_duration) as f32;
    let mut start = 0.0_f32;
    let keys = frames
        .iter()
        .enumerate()
        .filter_map(|(index, frame)| {
            let frame = frame.as_table()?;
            let duration = frame
                .get("duration")
                .map(|value| timeline_number_f64(Some(value)))
                .unwrap_or(frame_duration.max(0.0)) as f32;
            let source = frame
                .get("sprite")
                .and_then(toml::Value::as_str)
                .unwrap_or_default()
                .to_string();
            let key = AnimationKeyView {
                index,
                lane_index: 0,
                label: format!("Frame {index}"),
                value: animation_sprite_value_label(&source),
                source,
                time: start,
                duration,
            };
            start += duration;
            Some(key)
        })
        .collect::<Vec<_>>();
    let lanes = vec![AnimationLaneView {
        index: 0,
        id: "sprite".to_string(),
        group: "SpriteRenderer2D".to_string(),
        name: "Sprite".to_string(),
        value_kind: "AssetRef<Sprite>".to_string(),
        summary: format!("{} sprite keys", keys.len()),
        keys,
    }];
    let key_count = lanes.iter().map(|lane| lane.keys.len()).sum::<usize>();
    Some(AnimationPanelView {
        asset_id: asset.id.clone(),
        asset_name: asset.name.clone(),
        context_label: "Animation Clip2D".to_string(),
        status_label: format!("Editable sprite clip · {key_count} keys"),
        clip_kind: ANIMATION_CLIP_2D_DATA_TYPE.to_string(),
        editable: true,
        duration,
        frame_duration: frame_duration as f32,
        sample_rate: if frame_duration > 0.0 {
            (1.0 / frame_duration) as f32
        } else {
            0.0
        },
        loop_mode: toml_string_or_empty(&table, "loop_mode"),
        direction: toml_string_or_empty(&table, "direction"),
        lanes,
    })
}

fn animation_sprite_value_label(source: &str) -> String {
    source
        .rsplit_once("#sprite/")
        .map(|(_, name)| name)
        .or_else(|| source.rsplit('/').next())
        .unwrap_or(source)
        .to_string()
}

fn selected_animation_asset_view(
    asset: &AssetEntry,
    project_dir: &Path,
) -> Option<AnimationPanelView> {
    selected_animation_clip2d_view(asset, project_dir)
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
        .and_then(toml::Value::as_table)
        .and_then(|component| component.get("Clip"))
        .and_then(toml::Value::as_str)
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
        clip_kind: ANIMATION_CLIP_2D_DATA_TYPE.to_string(),
        editable: false,
        duration: 0.0,
        frame_duration: 0.0,
        sample_rate: 0.0,
        loop_mode: String::new(),
        direction: String::new(),
        lanes: Vec::new(),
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

    let Some(mut view) = selected_animation_clip2d_view(asset, project_dir) else {
        return Some(animation_node_error_view(
            node,
            asset.id.clone(),
            format!("Animator2D clip is not AnimationClip2D: {}", asset.path),
        ));
    };

    let key_count = view.lanes.iter().map(|lane| lane.keys.len()).sum::<usize>();
    view.context_label = format!("Animator2D: {node_label}");
    view.status_label = format!("Node-bound sprite clip · {key_count} keys");
    view.editable = false;
    Some(view)
}

/// Parse the active selection into an [`AnimationPanelView`]. Direct
/// `AnimationClip2D`/`AnimationClip3D` asset selection opens the clip asset;
/// selected world nodes with an explicit `Animator2D.Clip` binding open the
/// bound `AnimationClip2D` in node context.
pub(crate) fn selected_animation_view(state: &EditorState) -> Option<AnimationPanelView> {
    let project_dir = open_project_dir_from_state(state).ok()?;
    state
        .selected_asset()
        .and_then(|asset| selected_animation_asset_view(asset, &project_dir))
        .or_else(|| selected_animation_node_view(state, &project_dir))
}
