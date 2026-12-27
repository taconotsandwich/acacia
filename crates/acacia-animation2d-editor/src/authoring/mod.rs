//! Transactional 2D skeletal rig, constraint, mesh-baking, weight-painting,
//! FFD deform, curve-channel, and interactive session authoring operations
//! committed through [`EditorSession`]'s journaled `AssetDocument` history.

pub mod async_bake;
pub mod clip_keys;
pub mod gestures;
pub(crate) mod imported;
pub mod rig;
pub mod session_tool;
pub mod skin_weights;

use acacia_editor::project::{AssetDocument, AssetFilesystemOperation, EditorProjectError, OnImportFailure};
use acacia_editor::session::edit_context::ASSET_EDIT_REFRESH_HINTS;
use acacia_editor::session::{EditorCommandResult, EditorSession};
use acacia_editor::state::EditorState;
use acacia_import::ProjectImportService;

pub use async_bake::{
    MeshBakeJobOutcome2D, MeshBakeJobRequest2D, MeshBakeWorker2D, SpriteMeshBakeSpec2D, poll_skin_mesh_bake,
    shared_mesh_bake_worker, submit_skin_mesh_bake,
};
pub use clip_keys::{
    AuthoredKeyCurve2D, ChannelKeyEdit2D, ClipChannelDescriptor2D, ScalarSpanCurve2D, SkeletalClipPreview2D,
    inspect_clip_2d_channels, set_clip_2d_channel_keys, set_clip_2d_key_curve,
};
pub use rig::{
    BoneSetupPatch2D, ConstraintAuthoringSpec2D, add_skeleton_2d_bone, reparent_skeleton_2d_bone,
    set_skeleton_2d_bone_setup, upsert_skeleton_2d_constraint,
};
pub use session_tool::{
    AuthoringToolMode2D, InspectedAttachment2D, InspectedBone2D, SkeletonAuthoringConfigPatch2D,
    SkeletonAuthoringSession2D, close_skeleton_authoring_tool_2d, configure_skeleton_authoring_tool_2d,
    inspect_skeleton_authoring_state_2d, scrub_skeletal_clip_preview_2d,
};
pub use skin_weights::{
    WeightStrokeDab2D, apply_baked_mesh_to_skin_2d, apply_ffd_vertex_stroke_to_clip_2d,
    apply_ffd_vertex_stroke_to_clip_2d_with_transform, paint_skin_2d_weight_stroke,
    paint_skin_2d_weight_stroke_with_transform, set_skeleton_2d_bone_setup_from_skeleton_space,
};

pub(crate) const SKELETON_2D_TYPE: &str = "acacia.animation2d.skeleton2d";
pub(crate) const SKIN_2D_TYPE: &str = "acacia.animation2d.skin2d";
pub(crate) const ANIMATION_CLIP_2D_TYPE: &str = "acacia.animation2d.animationclip2d";

pub(crate) fn invalid_edit(message: impl Into<String>) -> EditorProjectError {
    EditorProjectError::InvalidAnimationClipEdit(message.into())
}

pub(crate) fn rewrite_toml_asset_journaled(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    allowed_types: &[&str],
    label: String,
    mutate: impl FnOnce(&str, &mut toml_edit::DocumentMut) -> Result<(), EditorProjectError>,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let not_editable = || EditorProjectError::NotEditableAnimationClip(asset_id.to_string());
    let document = AssetDocument::open(state, asset_id).map_err(|error| match error {
        EditorProjectError::NotEditableAsset(_) => not_editable(),
        other => other,
    })?;
    let header = document.type_header().unwrap_or_default();
    if !allowed_types.iter().any(|&allowed| allowed == header) {
        return Err(not_editable());
    }
    document.rewrite(
        service,
        state,
        &label,
        "animation2d",
        OnImportFailure::RevertAndReimport,
        |before| {
            let text = std::str::from_utf8(before).map_err(|_| not_editable())?;
            let mut parsed = text
                .parse::<toml_edit::DocumentMut>()
                .map_err(|err| invalid_edit(format!("existing {header} document is not valid TOML: {err}")))?;
            mutate(&header, &mut parsed)?;
            let after = parsed.to_string().into_bytes();
            Ok((after != before).then_some(after))
        },
    )
}

pub(crate) fn commit_authoring_operation(
    session: &mut EditorSession,
    outcome: Result<AssetFilesystemOperation, EditorProjectError>,
    error_prefix: &str,
) -> EditorCommandResult {
    let result = session
        .edit_context()
        .commit_with(
            outcome.map(|operation| (operation, ())),
            "animation2d",
            &ASSET_EDIT_REFRESH_HINTS,
            |operation, ()| {
                (
                    format!("{}.", operation.label),
                    format!("{} had no effect.", operation.label),
                )
            },
            |_, ()| {},
            |session, err| session.edit_context().report(error_prefix, "animation2d", err),
        )
        .0;
    if result.is_success() {
        session_tool::refresh_open_authoring_session(session);
    }
    result
}

#[cfg(test)]
#[path = "../tests/clip_authoring.rs"]
mod clip_authoring_tests;
#[cfg(all(test, feature = "shell"))]
#[path = "../tests/curve_regressions.rs"]
mod curve_regression_tests;
#[cfg(all(test, feature = "world-view"))]
#[path = "../tests/space_and_revert.rs"]
mod space_and_revert_tests;
#[cfg(test)]
#[path = "../tests/picking_and_authoring.rs"]
mod tests;
#[cfg(all(test, feature = "shell"))]
#[path = "../tests/user_tools.rs"]
mod user_tool_tests;
#[cfg(all(test, feature = "shell"))]
#[path = "../tests/window_regressions.rs"]
mod window_regression_tests;
