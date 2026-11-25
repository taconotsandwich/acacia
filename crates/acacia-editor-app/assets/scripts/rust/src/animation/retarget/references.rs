//! The retarget panel's reference fields: two skeletons and a preview clip from
//! the project's assets, and bones from the skeleton a row's side names.

use std::sync::Arc;

use acacia_animation3d_editor::{
    presentation::retarget::{path_label, stamp},
    retarget_authoring::{
        AnimationClip3D, BonePath, RetargetEditorSnapshot, RetargetMapEdit, Skeleton,
    },
    session::RetargetEditing,
};
use acacia_core::{Asset, AssetId};
use acacia_editor::{
    presentation::options::ReferenceOptionRow,
    session::{EditorCommandResult, EditorSession},
    state::{EditorPanelSnapshot, SkeletonPoseView},
};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui::script::UiActionEvent;
use acacia_ui_api::{UiElementId, UiEventId, UiEventPhase};

use crate::reference_field::{ReferenceField, ReferenceTarget};

#[derive(Clone, Copy)]
enum Slot {
    SourceSkeleton,
    TargetSkeleton,
    PreviewClip,
    MappingBone {
        index: usize,
        source: bool,
    },
    ChainBone {
        index: usize,
        source: bool,
        tip: bool,
    },
}

impl Slot {
    fn of(id: &str, row: Option<usize>) -> Option<Self> {
        let mapping = |source| row.map(|index| Self::MappingBone { index, source });
        let chain = |source, tip| row.map(|index| Self::ChainBone { index, source, tip });
        match id {
            "retarget-source" => Some(Self::SourceSkeleton),
            "retarget-target" => Some(Self::TargetSkeleton),
            "retarget-clip" => Some(Self::PreviewClip),
            "retarget-bone-source" => mapping(true),
            "retarget-bone-target" => mapping(false),
            "retarget-chain-source-root" => chain(true, false),
            "retarget-chain-source-tip" => chain(true, true),
            "retarget-chain-target-root" => chain(false, false),
            "retarget-chain-target-tip" => chain(false, true),
            _ => None,
        }
    }

    /// Whether the slot reads the source skeleton's bones or the target's; `None`
    /// for a slot that holds an asset.
    fn bone_side(self) -> Option<bool> {
        match self {
            Self::MappingBone { source, .. } | Self::ChainBone { source, .. } => Some(source),
            _ => None,
        }
    }

    fn pose(self, view: &RetargetEditorSnapshot) -> Option<&SkeletonPoseView> {
        if self.bone_side()? {
            view.source_skeleton.as_ref()
        } else {
            view.target_skeleton.as_ref()
        }
    }

    /// The bone the slot holds now.
    fn path(self, view: &RetargetEditorSnapshot) -> Option<&BonePath> {
        match self {
            Self::MappingBone { index, source } => {
                let mapping = view.descriptor.mappings.get(index)?;
                Some(if source {
                    &mapping.source
                } else {
                    &mapping.target
                })
            }
            Self::ChainBone { index, source, tip } => {
                let chain = view.descriptor.chains.get(index)?;
                let side = if source { &chain.source } else { &chain.target };
                Some(if tip { &side.tip } else { &side.root })
            }
            _ => None,
        }
    }

    fn value(self, view: &RetargetEditorSnapshot) -> String {
        match self {
            Self::SourceSkeleton => view.descriptor.source_skeleton.to_string(),
            Self::TargetSkeleton => view.descriptor.target_skeleton.to_string(),
            Self::PreviewClip => view
                .preview
                .as_ref()
                .map_or_else(String::new, |preview| preview.clip_id.to_string()),
            _ => self
                .path(view)
                .zip(self.pose(view))
                .and_then(|(path, pose)| pose.bones.iter().find(|bone| bone.path == path.0))
                .map_or_else(String::new, |bone| bone.index.to_string()),
        }
    }

    fn bone_edit(
        self,
        view: &RetargetEditorSnapshot,
        value: &str,
    ) -> Result<RetargetMapEdit, String> {
        let path = value
            .parse::<usize>()
            .ok()
            .and_then(|bone| self.pose(view)?.bones.get(bone))
            .map(|bone| BonePath(bone.path.clone()))
            .ok_or("The bone is no longer available.")?;
        match self {
            Self::MappingBone { index, source } => {
                let mut mapping = view
                    .descriptor
                    .mappings
                    .get(index)
                    .cloned()
                    .ok_or("Mapping no longer exists.")?;
                *(if source {
                    &mut mapping.source
                } else {
                    &mut mapping.target
                }) = path;
                Ok(RetargetMapEdit::SetMapping { index, mapping })
            }
            Self::ChainBone { index, source, tip } => {
                let mut mapping = view
                    .descriptor
                    .chains
                    .get(index)
                    .cloned()
                    .ok_or("Chain no longer exists.")?;
                let side = if source {
                    &mut mapping.source
                } else {
                    &mut mapping.target
                };
                *(if tip { &mut side.tip } else { &mut side.root }) = path;
                Ok(RetargetMapEdit::SetChain { index, mapping })
            }
            _ => Err("Unknown retarget action.".into()),
        }
    }

    fn commit(
        self,
        session: &mut EditorSession,
        expected: &str,
        value: &str,
    ) -> Result<EditorCommandResult, String> {
        let view = session
            .retarget_snapshot()
            .filter(|view| stamp(view) == expected)
            .ok_or("The retarget draft changed. Retry using the refreshed controls.")?;
        let asset = || {
            value
                .parse::<AssetId>()
                .map_err(|_| "Invalid asset identity.".to_owned())
        };
        let edit = match self {
            Self::PreviewClip if value.is_empty() => return Ok(session.clear_retarget_preview()),
            Self::PreviewClip => return Ok(session.set_retarget_preview_clip(asset()?)),
            Self::SourceSkeleton | Self::TargetSkeleton if value.is_empty() => {
                return Err("A retarget map needs both skeletons.".into());
            }
            Self::SourceSkeleton => RetargetMapEdit::SourceSkeleton(asset()?),
            Self::TargetSkeleton => RetargetMapEdit::TargetSkeleton(asset()?),
            _ => self.bone_edit(&view, value)?,
        };
        Ok(session.edit_retarget_map(edit))
    }
}

/// One slot, for as long as the draft stays as the picker found it.
struct RetargetReference {
    slot: Slot,
    stamp: String,
}

impl ReferenceTarget for RetargetReference {
    fn current(&self, snapshot: &EditorPanelSnapshot) -> bool {
        snapshot
            .extensions
            .get::<RetargetEditorSnapshot>()
            .is_some_and(|view| stamp(view) == self.stamp)
    }

    fn commit(&self, session: &SessionHandle, value: &str) -> Result<(), String> {
        let (slot, stamp, value) = (self.slot, self.stamp.clone(), value.to_owned());
        super::run(session, move |session| slot.commit(session, &stamp, &value))
            .unwrap_or_else(|| Err("Editor session has stopped.".into()))
    }

    fn options(&self, snapshot: &EditorPanelSnapshot) -> Option<Vec<ReferenceOptionRow>> {
        self.slot.bone_side()?;
        let pose = snapshot
            .extensions
            .get::<RetargetEditorSnapshot>()
            .and_then(|view| self.slot.pose(view));
        Some(pose.map_or_else(Vec::new, bone_rows))
    }
}

fn bone_rows(pose: &SkeletonPoseView) -> Vec<ReferenceOptionRow> {
    pose.bones
        .iter()
        .map(|bone| ReferenceOptionRow {
            label: bone.path.last().cloned().unwrap_or_default(),
            value: bone.index.to_string(),
            path: path_label(&bone.path),
            depth: bone.path.len().saturating_sub(1) as i32,
            ..ReferenceOptionRow::default()
        })
        .collect()
}

/// The reference field a press in the retarget panel asks to open.
pub(in crate::animation) fn reference_field(
    event: &UiActionEvent,
    session: &SessionHandle,
) -> Option<(ReferenceField, UiElementId)> {
    if event.what() != (UiEventId::Command, UiEventPhase::End) {
        return None;
    }
    let row = event.item_text_key().and_then(|key| key.parse().ok());
    let slot = Slot::of(event.authored_id(), row)?;
    let snapshot = session.read().snapshot;
    let view = snapshot.extensions.get::<RetargetEditorSnapshot>()?;
    let (kind, filter) = match slot {
        Slot::SourceSkeleton | Slot::TargetSkeleton => ("asset", Skeleton::TYPE_NAME),
        Slot::PreviewClip => ("asset", AnimationClip3D::TYPE_NAME),
        _ => ("list", ""),
    };
    let field = ReferenceField {
        kind: kind.into(),
        filter: filter.into(),
        value: slot.value(view),
        target: Arc::new(RetargetReference {
            slot,
            stamp: stamp(view),
        }),
    };
    Some((field, event.source()))
}
