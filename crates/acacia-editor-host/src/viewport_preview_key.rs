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
