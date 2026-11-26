use acacia_editor::project::{
    AssetDocument, AssetFilesystemOperation, EditorProjectError, OnImportFailure,
    load_asset_registry, normalize_asset_stem, open_project_dir_from_state,
};
use acacia_editor::state::EditorState;
use acacia_import::ProjectImportService;

use super::{ANIMATION_CLIP_3D_DATA_TYPE, SPRITE_ANIMATION_CLIP_DATA_TYPE, parse_asset_id};

#[path = "animation/events.rs"]
mod events;
#[path = "animation/imported.rs"]
mod imported;
#[path = "animation/keys.rs"]
mod keys;
#[path = "animation/sprite_frames.rs"]
mod sprite_frames;
#[path = "animation/view.rs"]
mod view;
pub(super) use events::push_event_lanes;
pub(crate) use imported::{
    make_editable_clip_copy, refresh_clip_from_source, selected_clip_source,
};
pub(crate) use keys::animation_clip3d_edit_key;
pub(crate) use sprite_frames::{
    create_sprite_clip_asset, sprite_animation_clip_add_frame, sprite_animation_clip_move_frame,
    sprite_animation_clip_remove_frame, sprite_animation_clip_set_direction,
    sprite_animation_clip_set_frame_sprite, sprite_animation_clip_set_repeat_count,
};
pub(super) use view::animation_clip_inspector_fields;
pub(crate) use view::selected_animation_view;

/// The directions `PlaybackDirection` reads from a clip document.
const SPRITE_CLIP_DIRECTIONS: [&str; 4] = ["forward", "ping_pong", "reverse", "ping_pong_reverse"];

/// Create an empty animation-clip asset at `assets/animations/<name>.acaciadata`
/// and reconcile it into the registry. Returns the project-relative path. The
/// clip starts with no skeleton and no tracks; the Animation window inspects it
/// as an animation-clip context rather than a timeline asset.
pub fn create_animation_clip_asset(
    service: &ProjectImportService,
    state: &mut EditorState,
    name: &str,
    duration: f32,
    sample_rate: f32,
) -> Result<String, EditorProjectError> {
    let source = format!(
        "type = \"acacia.animation3d.animationclip3d\"\n\
         schema = \"acacia.animation_clip_3d.v1\"\n\
         duration = {}\n\
         sample_rate = {}\n\
         loop_mode = \"Once\"\n",
        duration.max(0.0),
        sample_rate.max(1.0)
    );
    create_clip_source(service, state, name, &source)
}

/// Write a new clip's source at `assets/animations/<name>.acaciadata` and reconcile
/// it into the registry. Returns the project-relative path.
fn create_clip_source(
    service: &ProjectImportService,
    state: &mut EditorState,
    name: &str,
    source: &str,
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
    std::fs::write(&clip_path, source)?;
    state.set_assets(load_asset_registry(service, &project_dir)?);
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

fn sprite_animation_clip_frames_mut(
    document: &mut toml_edit::DocumentMut,
) -> Result<&mut toml_edit::ArrayOfTables, EditorProjectError> {
    document
        .as_table_mut()
        .get_mut("frames")
        .and_then(toml_edit::Item::as_array_of_tables_mut)
        .ok_or_else(|| {
            EditorProjectError::InvalidAnimationClipEdit(
                "SpriteAnimationClip.frames must be an array of frame tables".to_string(),
            )
        })
}

fn edit_animation_clip_document_journaled(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    expected_type: &str,
    label: String,
    validate_reimport: bool,
    mutate: impl FnOnce(&mut toml_edit::DocumentMut) -> Result<(), EditorProjectError>,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let not_editable = || EditorProjectError::NotEditableAnimationClip(asset_id.to_string());
    let document = AssetDocument::open(state, asset_id).map_err(|error| match error {
        EditorProjectError::NotEditableAsset(_) => not_editable(),
        error => error,
    })?;
    if document.type_header().as_deref() != Some(expected_type) {
        return Err(not_editable());
    }
    let on_failure = if validate_reimport {
        OnImportFailure::RevertAndReimport
    } else {
        OnImportFailure::Keep
    };
    document.rewrite(service, state, &label, "animation", on_failure, |before| {
        let text = std::str::from_utf8(before).map_err(|_| not_editable())?;
        let mut document = text.parse::<toml_edit::DocumentMut>().map_err(|err| {
            EditorProjectError::InvalidAnimationClipEdit(format!(
                "existing {expected_type} is not valid TOML: {err}"
            ))
        })?;
        mutate(&mut document)?;
        let after = document.to_string().into_bytes();
        Ok((after != before).then_some(after))
    })
}

pub(crate) fn sprite_animation_clip_set_sample_rate(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    sample_rate: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let sample_rate = animation_positive_value(sample_rate, "sample rate")?;
    let frame_duration = 1.0 / sample_rate;
    edit_animation_clip_document_journaled(
        service,
        state,
        asset_id,
        SPRITE_ANIMATION_CLIP_DATA_TYPE,
        format!("Edit animation clip {asset_id}.sample_rate"),
        false,
        move |document| {
            for frame in sprite_animation_clip_frames_mut(document)?.iter_mut() {
                frame["duration"] = toml_edit::value(frame_duration);
            }
            Ok(())
        },
    )
}

pub(crate) fn animation_clip3d_set_sample_rate(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    sample_rate: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let sample_rate = animation_positive_value(sample_rate, "sample rate")?;
    edit_animation_clip_document_journaled(
        service,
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

pub(crate) fn sprite_animation_clip_set_key_duration(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    key_index: usize,
    duration: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let duration = animation_positive_value(duration, "key duration")?;
    edit_animation_clip_document_journaled(
        service,
        state,
        asset_id,
        SPRITE_ANIMATION_CLIP_DATA_TYPE,
        format!("Edit animation clip {asset_id}.frames[{key_index}].duration"),
        false,
        move |document| {
            let frames = sprite_animation_clip_frames_mut(document)?;
            let frame = frames.get_mut(key_index).ok_or_else(|| {
                EditorProjectError::InvalidAnimationClipEdit(format!(
                    "frame index {key_index} is outside the SpriteAnimationClip frame range"
                ))
            })?;
            frame["duration"] = toml_edit::value(duration);
            Ok(())
        },
    )
}

#[cfg(test)]
#[path = "../tests/project/animation.rs"]
mod tests;
