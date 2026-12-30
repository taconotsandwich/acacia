//! The animation package's project files: clip documents and their keys,
//! sprite frames, imported skeletons and clips, montages, motion databases
//! and retarget maps, read and written through the editor's project API.

use acacia_core::{Asset, AssetId};
use acacia_editor::project::EditorProjectError;

mod animation;
mod clip_preview;
pub(crate) mod draft;
mod montage;
mod motion_database;
pub(crate) mod registration;
mod retarget;
mod skeleton;

pub use animation::create_animation_clip_asset;
pub(crate) use animation::{
    animation_clip3d_edit_key, animation_clip3d_set_sample_rate, create_sprite_clip_asset, make_editable_clip_copy,
    refresh_clip_from_source, selected_animation_view, selected_clip_source, sprite_animation_clip_add_frame,
    sprite_animation_clip_move_frame, sprite_animation_clip_remove_frame, sprite_animation_clip_set_direction,
    sprite_animation_clip_set_frame_sprite, sprite_animation_clip_set_key_duration,
    sprite_animation_clip_set_repeat_count, sprite_animation_clip_set_sample_rate,
};
pub(crate) use clip_preview::{focused_clip_view, imported_clip_view, read_clip_preview};
pub(crate) use montage::{commit_montage_edit, create_montage_asset, open_montage_source, read_montage_player};
pub(crate) use motion_database::{
    check_motion_database, commit_motion_database_edit, create_motion_database_asset, open_motion_database_source,
    read_motion_database_retarget,
};
pub(crate) use retarget::{
    commit_retarget_map_edit, create_retarget_map, open_retarget_map_source, read_retarget_preview,
    read_retarget_skeletons,
};
#[cfg(feature = "graph")]
pub(crate) use skeleton::read_imported_skeleton;
pub(crate) use skeleton::{
    SkeletonBonesReadError, inspect_skeleton, read_imported_skeleton_from_project, selected_skeleton_view,
    skeleton_view_for_asset,
};

/// The `type` header of a sprite clip document.
const SPRITE_ANIMATION_CLIP_DATA_TYPE: &str = "acacia.animation2d.spriteanimationclip";
/// The `type` header of a 2D skeletal clip document.
#[cfg(feature = "animation2d")]
const ANIMATION_CLIP_2D_DATA_TYPE: &str = "acacia.animation2d.animationclip2d";
/// The `type` header of a 3D clip document.
const ANIMATION_CLIP_3D_DATA_TYPE: &str = <acacia_animation3d::AnimationClip3D as Asset>::TYPE_NAME;

fn parse_asset_id(asset_id: &str) -> Result<AssetId, EditorProjectError> {
    asset_id
        .parse::<AssetId>()
        .map_err(|_| EditorProjectError::AssetNotFound(asset_id.to_string()))
}
