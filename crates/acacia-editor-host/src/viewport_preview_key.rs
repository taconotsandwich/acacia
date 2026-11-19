use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ViewportPreviewKey {
    World,
    Empty {
        context: &'static str,
    },
    StaticImage {
        asset_id: String,
        source_path: String,
        import_action_sha256: String,
    },
    NodeAsset {
        asset_id: String,
        source_path: String,
        selected_node_id: String,
        source_stamp: ViewportSourceStamp,
    },
    #[cfg(all(
        feature = "editor-package-acacia-animation3d",
        feature = "editor-package-acacia-editor"
    ))]
    Skeleton {
        asset_id: String,
        object_sha256: String,
        selected: Option<usize>,
        mode: acacia_editor::state::SkeletonPreviewMode,
    },
    #[cfg(all(
        feature = "editor-package-acacia-animation3d",
        feature = "editor-package-acacia-editor"
    ))]
    Retarget {
        asset_id: acacia_core::AssetId,
        clip_id: Option<acacia_core::AssetId>,
        source_skeleton: acacia_core::AssetId,
        target_skeleton: acacia_core::AssetId,
        draft_revision: u64,
        preview_revision: u64,
    },
    #[cfg(all(
        feature = "editor-package-acacia-animation3d",
        feature = "editor-package-acacia-editor"
    ))]
    Clip {
        asset_id: String,
        skeleton_id: Option<acacia_core::AssetId>,
        revision: u64,
        selected: Option<usize>,
    },
    #[cfg(all(
        feature = "editor-package-acacia-animation3d",
        feature = "editor-package-acacia-editor"
    ))]
    Montage {
        asset_id: acacia_core::AssetId,
        draft_revision: u64,
        preview_revision: u64,
    },
    #[cfg(all(
        feature = "editor-package-acacia-animation3d",
        feature = "editor-package-acacia-editor"
    ))]
    MotionDatabase {
        asset_id: acacia_core::AssetId,
        draft_revision: u64,
        preview_revision: u64,
    },
    #[cfg(all(
        feature = "editor-package-acacia-animation3d",
        feature = "editor-package-acacia-graph",
        feature = "editor-package-acacia-editor"
    ))]
    Ik {
        asset_id: acacia_core::AssetId,
        skeleton: Option<acacia_core::AssetId>,
        node: Option<String>,
        revision: u64,
        preview_revision: u64,
    },
    #[cfg(all(
        feature = "editor-package-acacia-animation3d",
        feature = "editor-package-acacia-editor"
    ))]
    PoseGraph {
        asset_id: acacia_core::AssetId,
        revision: u64,
    },
    #[cfg(all(
        feature = "editor-package-acacia-animation3d",
        feature = "editor-package-acacia-editor"
    ))]
    PoseMask {
        asset_id: acacia_core::AssetId,
        node: String,
        /// The bits of each bone's weight.
        weights: Vec<u64>,
        selected: Option<usize>,
        /// Of the running preview it shows the weights on, if one runs.
        pose_revision: Option<u64>,
    },
    #[cfg(feature = "editor-package-acacia-ui")]
    UiDocument {
        asset_id: String,
        source_path: String,
        preview_mode: &'static str,
        render_size: [u32; 2],
        source_stamp: ViewportSourceStamp,
    },
}

#[cfg(all(
    feature = "editor-package-acacia-animation3d",
    feature = "editor-package-acacia-editor"
))]
impl ViewportPreviewKey {
    /// Pose edits and scrubbing preserve orbit; selecting another rig or clip
    /// frames its potentially different model-space bounds.
    pub fn preserves_retarget_framing(&self, previous: Option<&Self>) -> bool {
        match (self, previous) {
            (
                Self::Retarget {
                    asset_id,
                    clip_id,
                    source_skeleton,
                    target_skeleton,
                    ..
                },
                Some(Self::Retarget {
                    asset_id: old_asset,
                    clip_id: old_clip,
                    source_skeleton: old_source,
                    target_skeleton: old_target,
                    ..
                }),
            ) => {
                asset_id == old_asset
                    && clip_id == old_clip
                    && source_skeleton == old_source
                    && target_skeleton == old_target
            }
            (
                Self::Montage { asset_id, .. },
                Some(Self::Montage {
                    asset_id: old_asset,
                    ..
                }),
            )
            | (
                Self::MotionDatabase { asset_id, .. },
                Some(Self::MotionDatabase {
                    asset_id: old_asset,
                    ..
                }),
            ) => asset_id == old_asset,
            #[cfg(all(
                feature = "editor-package-acacia-animation3d",
                feature = "editor-package-acacia-graph",
                feature = "editor-package-acacia-editor"
            ))]
            (
                Self::Ik {
                    asset_id, skeleton, ..
                },
                Some(Self::Ik {
                    asset_id: old_asset,
                    skeleton: old_skeleton,
                    ..
                }),
            ) => asset_id == old_asset && skeleton == old_skeleton,
            _ => false,
        }
    }

    /// A clip's pose moves inside fixed bounds, so only another clip or
    /// skeleton frames again.
    pub fn preserves_clip_framing(&self, previous: Option<&Self>) -> bool {
        match (self, previous) {
            (
                Self::Clip {
                    asset_id,
                    skeleton_id,
                    ..
                },
                Some(Self::Clip {
                    asset_id: old_asset,
                    skeleton_id: old_skeleton,
                    ..
                }),
            ) => asset_id == old_asset && skeleton_id == old_skeleton,
            _ => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ViewportSourceStamp {
    len: u64,
    modified_nanos: u128,
}

pub fn viewport_source_stamp(path: &Path) -> Result<ViewportSourceStamp, String> {
    let metadata = std::fs::metadata(path)
        .map_err(|err| format!("Failed to inspect {}: {err}", path.display()))?;
    let modified_nanos = metadata
        .modified()
        .ok()
        .and_then(|modified| modified.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    Ok(ViewportSourceStamp {
        len: metadata.len(),
        modified_nanos,
    })
}

#[cfg(all(
    test,
    feature = "editor-package-acacia-animation3d",
    feature = "editor-package-acacia-editor"
))]
#[path = "tests/viewport_preview_key.rs"]
mod tests;
