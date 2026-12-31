//! Edits to a sprite clip's frame list and clip-wide fields. Like the timing edits
//! beside them they write what was asked for and let a failed import show as a
//! diagnostic, so a frame can be added before it has a sprite.

use acacia_import::ProjectImportService;
use toml_edit::{ArrayOfTables, DocumentMut, Item, Table};

use acacia_editor::state::EditorState;

use super::{
    SPRITE_ANIMATION_CLIP_DATA_TYPE, SPRITE_CLIP_DIRECTIONS, create_clip_source,
    edit_animation_clip_document_journaled, sprite_animation_clip_frames_mut,
};
use acacia_editor::project::{AssetFilesystemOperation, EditorProjectError};

/// How long a frame added to a clip with no frame to copy lasts, in seconds.
const NEW_FRAME_DURATION: f64 = 0.1;

fn invalid(message: impl Into<String>) -> EditorProjectError {
    EditorProjectError::InvalidAnimationClipEdit(message.into())
}

/// Create a sprite clip with no frames and reconcile it into the registry, as one
/// undo step. Returns the step and the project-relative path. It does not import
/// until it has a frame: the panel says so and offers to add one, as it does for a
/// clip whose frames were all lost.
pub(crate) fn create_sprite_clip_asset(
    service: &ProjectImportService,
    state: &mut EditorState,
    name: &str,
) -> Result<(AssetFilesystemOperation, String), EditorProjectError> {
    let source = format!(
        "type = \"{SPRITE_ANIMATION_CLIP_DATA_TYPE}\"\n\
         schema = \"acacia.sprite_animation_clip\"\n\
         repeat_count = 0\n\
         direction = \"forward\"\n\
         frames = []\n"
    );
    create_clip_source(service, state, name, &source)
}

fn edit_clip(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    label: String,
    mutate: impl FnOnce(&mut DocumentMut) -> Result<(), EditorProjectError>,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    edit_animation_clip_document_journaled(
        service,
        state,
        asset_id,
        SPRITE_ANIMATION_CLIP_DATA_TYPE,
        label,
        false,
        mutate,
    )
}

fn out_of_range(index: usize) -> EditorProjectError {
    invalid(format!(
        "frame index {index} is outside the SpriteAnimationClip frame range"
    ))
}

/// A frame's fields. Frames trade these rather than swapping tables: `toml_edit`
/// prints a parsed table at the position it was read from, so a table moved within
/// the array would print where it started.
fn frame_fields(frames: &ArrayOfTables, index: usize) -> Result<Vec<(String, Item)>, EditorProjectError> {
    let frame = frames.get(index).ok_or_else(|| out_of_range(index))?;
    Ok(frame.iter().map(|(key, item)| (key.to_owned(), item.clone())).collect())
}

fn set_frame_fields(
    frames: &mut ArrayOfTables,
    index: usize,
    fields: Vec<(String, Item)>,
) -> Result<(), EditorProjectError> {
    let frame = frames.get_mut(index).ok_or_else(|| out_of_range(index))?;
    frame.clear();
    for (key, item) in fields {
        frame.insert(&key, item);
    }
    Ok(())
}

/// The clip's frames, making the array of tables a clip with none has yet to hold.
fn frames_to_add_to(document: &mut DocumentMut) -> Result<&mut ArrayOfTables, EditorProjectError> {
    let table = document.as_table_mut();
    let none_yet = table
        .get("frames")
        .is_none_or(|frames| frames.as_array().is_some_and(|frames| frames.is_empty()));
    if none_yet {
        table.insert("frames", Item::ArrayOfTables(ArrayOfTables::new()));
    }
    sprite_animation_clip_frames_mut(document)
}

/// Move the frame at `index` to `target`, trading places with the frame there.
pub(crate) fn sprite_animation_clip_move_frame(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    index: usize,
    target: usize,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    edit_clip(
        service,
        state,
        asset_id,
        format!("Move animation clip {asset_id}.frames[{index}]"),
        move |document| {
            let frames = sprite_animation_clip_frames_mut(document)?;
            let moved = frame_fields(frames, index)?;
            let displaced = frame_fields(frames, target)?;
            set_frame_fields(frames, target, moved)?;
            set_frame_fields(frames, index, displaced)
        },
    )
}

/// Add a frame copied from the one at `after`, right behind it. A clip with no
/// frame to copy gets one with no sprite yet.
pub(crate) fn sprite_animation_clip_add_frame(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    after: Option<usize>,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    edit_clip(
        service,
        state,
        asset_id,
        format!("Add animation clip {asset_id} frame"),
        move |document| {
            let frames = frames_to_add_to(document)?;
            let Some(after) = after else {
                let mut frame = Table::new();
                frame.insert("sprite", toml_edit::value(""));
                frame.insert("duration", toml_edit::value(NEW_FRAME_DURATION));
                frames.push(frame);
                return Ok(());
            };
            let copy = frame_fields(frames, after)?;
            frames.push(Table::new());
            for index in (after + 2..frames.len()).rev() {
                let shifted = frame_fields(frames, index - 1)?;
                set_frame_fields(frames, index, shifted)?;
            }
            set_frame_fields(frames, after + 1, copy)
        },
    )
}

/// Remove a frame. The importer refuses a clip with none, so the last one stays.
pub(crate) fn sprite_animation_clip_remove_frame(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    index: usize,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    edit_clip(
        service,
        state,
        asset_id,
        format!("Remove animation clip {asset_id}.frames[{index}]"),
        move |document| {
            let frames = sprite_animation_clip_frames_mut(document)?;
            if frames.len() <= 1 {
                return Err(invalid("a sprite clip needs at least one frame"));
            }
            if index >= frames.len() {
                return Err(out_of_range(index));
            }
            frames.remove(index);
            Ok(())
        },
    )
}

pub(crate) fn sprite_animation_clip_set_frame_sprite(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    index: usize,
    sprite: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let sprite = sprite.trim();
    if sprite.is_empty() {
        return Err(invalid("a frame needs a sprite"));
    }
    edit_clip(
        service,
        state,
        asset_id,
        format!("Edit animation clip {asset_id}.frames[{index}].sprite"),
        move |document| {
            let frames = sprite_animation_clip_frames_mut(document)?;
            let frame = frames.get_mut(index).ok_or_else(|| out_of_range(index))?;
            frame["sprite"] = toml_edit::value(sprite);
            Ok(())
        },
    )
}

pub(crate) fn sprite_animation_clip_set_repeat_count(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    repeat_count: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let repeat_count = repeat_count.trim().parse::<u32>().map_err(|err| {
        invalid(format!(
            "repeat count must be a whole number, 0 to repeat forever: {err}"
        ))
    })?;
    edit_clip(
        service,
        state,
        asset_id,
        format!("Edit animation clip {asset_id}.repeat_count"),
        move |document| {
            document["repeat_count"] = toml_edit::value(i64::from(repeat_count));
            Ok(())
        },
    )
}

pub(crate) fn sprite_animation_clip_set_direction(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    direction: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    if !SPRITE_CLIP_DIRECTIONS.contains(&direction) {
        return Err(invalid(format!("{direction:?} is not a playback direction")));
    }
    edit_clip(
        service,
        state,
        asset_id,
        format!("Edit animation clip {asset_id}.direction"),
        move |document| {
            document["direction"] = toml_edit::value(direction);
            Ok(())
        },
    )
}
