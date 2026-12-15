//! The motion database panel's reference fields: a skeleton, clips and retarget
//! maps from the project's assets, and pose bones from the database's skeleton.

use std::sync::Arc;

use crate::{
    motion_database_authoring::{MotionDatabaseClip, MotionDatabaseEdit, MotionDatabaseEditorSnapshot},
    presentation::motion_database::stamp,
    retarget_authoring::{AnimationClip, RetargetMap, Skeleton},
    session::MotionDatabaseEditing,
};
use acacia_core::{Asset, AssetId};
use acacia_editor::{
    presentation::options::ReferenceOptionRow,
    session::{EditorCommandResult, EditorSession},
    state::EditorPanelSnapshot,
};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui_api::{UIElementId, UIEventId, UIEventPhase};
use acacia_ui_script::UIActionEvent;

use acacia_editor_ui::reference_field::{ReferenceField, ReferenceTarget};

#[derive(Clone, Copy)]
enum Slot {
    Skeleton,
    PoseBone(usize),
    NewPoseBone,
    Clip(usize),
    NewClip,
    Map(usize),
}

impl Slot {
    fn of(id: &str, row: Option<usize>) -> Option<Self> {
        match id {
            "motion-database-skeleton" => Some(Self::Skeleton),
            "motion-database-add-bone" => Some(Self::NewPoseBone),
            "motion-database-add-clip" => Some(Self::NewClip),
            "motion-database-bone" => row.map(Self::PoseBone),
            "motion-database-clip" => row.map(Self::Clip),
            "motion-database-map" => row.map(Self::Map),
            _ => None,
        }
    }

    fn lists_bones(self) -> bool {
        matches!(self, Self::PoseBone(_) | Self::NewPoseBone)
    }

    /// What the field holds now, marked in its list.
    fn value(self, view: &MotionDatabaseEditorSnapshot) -> String {
        let clip = |index: usize| view.source.clips.get(index);
        match self {
            Self::Skeleton => view.source.skeleton.to_string(),
            Self::PoseBone(index) => view.source.config.pose_bones.get(index).cloned().unwrap_or_default(),
            Self::Clip(index) => clip(index).map_or_else(String::new, |clip| clip.clip_id.to_string()),
            Self::Map(index) => clip(index)
                .and_then(|clip| clip.retarget)
                .map_or_else(String::new, |retarget| retarget.map.to_string()),
            Self::NewPoseBone | Self::NewClip => String::new(),
        }
    }

    fn commit(self, session: &mut EditorSession, expected: &str, value: &str) -> Result<EditorCommandResult, String> {
        let view = session
            .motion_database_snapshot()
            .filter(|view| stamp(view) == expected)
            .ok_or("The motion database draft changed. Retry using the refreshed controls.")?;
        let asset = || {
            value
                .parse::<AssetId>()
                .map_err(|_| "Invalid asset identity.".to_owned())
        };
        let edit = match self {
            Self::Map(index) if value.is_empty() => {
                return Ok(session.set_motion_database_clip_map(index, None));
            }
            Self::Map(index) => {
                return Ok(session.set_motion_database_clip_map(index, Some(asset()?)));
            }
            Self::Skeleton if value.is_empty() => {
                return Err("A motion database needs a skeleton.".into());
            }
            Self::Clip(_) if value.is_empty() => {
                return Err("Use Remove to take a clip out of the database.".into());
            }
            Self::NewClip if value.is_empty() => {
                return Err("Choose a clip to add.".into());
            }
            Self::Skeleton => MotionDatabaseEdit::Skeleton(asset()?),
            Self::PoseBone(index) => MotionDatabaseEdit::SetPoseBone {
                index,
                bone: value.to_owned(),
            },
            Self::NewPoseBone => MotionDatabaseEdit::AddPoseBone(value.to_owned()),
            Self::Clip(index) => {
                let clip = *view
                    .source
                    .clips
                    .get(index)
                    .ok_or("This clip is no longer in the database.")?;
                MotionDatabaseEdit::SetClip {
                    index,
                    clip: MotionDatabaseClip {
                        clip_id: asset()?,
                        ..clip
                    },
                }
            }
            Self::NewClip => MotionDatabaseEdit::AddClip(MotionDatabaseClip {
                clip_id: asset()?,
                retarget: None,
            }),
        };
        Ok(session.edit_motion_database(edit))
    }
}

/// One slot, for as long as the draft stays as the picker found it.
struct MotionDatabaseReference {
    slot: Slot,
    stamp: String,
}

impl ReferenceTarget for MotionDatabaseReference {
    fn current(&self, snapshot: &EditorPanelSnapshot) -> bool {
        snapshot
            .extensions
            .get::<MotionDatabaseEditorSnapshot>()
            .is_some_and(|view| stamp(view) == self.stamp)
    }

    fn commit(&self, session: &SessionHandle, value: &str) -> Result<(), acacia_editor_ui::actions::ShellActionError> {
        let (slot, stamp, value) = (self.slot, self.stamp.clone(), value.to_owned());
        super::super::run_preview_action(session, "motion-database", true, move |session| {
            slot.commit(session, &stamp, &value)
        })
        .unwrap_or_else(|| {
            Err(acacia_editor_ui::actions::ShellActionError::refused(
                "Editor session has stopped.",
            ))
        })
    }

    fn options(&self, snapshot: &EditorPanelSnapshot) -> Option<Vec<ReferenceOptionRow>> {
        if !self.slot.lists_bones() {
            return None;
        }
        let view = snapshot.extensions.get::<MotionDatabaseEditorSnapshot>();
        Some(view.map_or_else(Vec::new, bone_rows))
    }
}

fn bone_rows(view: &MotionDatabaseEditorSnapshot) -> Vec<ReferenceOptionRow> {
    view.bones
        .iter()
        .map(|bone| ReferenceOptionRow {
            label: bone.name.clone(),
            value: bone.name.clone(),
            path: bone.name.clone(),
            depth: bone.depth as i32,
            ..ReferenceOptionRow::default()
        })
        .collect()
}

/// The reference field a press in the motion database panel asks to open.
pub(in crate::shell::animation) fn reference_field(
    event: &UIActionEvent,
    session: &SessionHandle,
) -> Option<(ReferenceField, UIElementId)> {
    if event.what() != (UIEventId::Command, UIEventPhase::End) {
        return None;
    }
    let row = event.item_text_key().and_then(|key| key.parse().ok());
    let slot = Slot::of(event.authored_id(), row)?;
    let snapshot = session.read().snapshot;
    let view = snapshot.extensions.get::<MotionDatabaseEditorSnapshot>()?;
    let (kind, filter) = match slot {
        Slot::Skeleton => ("asset", Skeleton::TYPE_NAME),
        Slot::Clip(_) | Slot::NewClip => ("asset", AnimationClip::TYPE_NAME),
        Slot::Map(_) => ("asset", RetargetMap::TYPE_NAME),
        Slot::PoseBone(_) | Slot::NewPoseBone => ("list", ""),
    };
    let field = ReferenceField {
        kind: kind.into(),
        filter: filter.into(),
        value: slot.value(view),
        target: Arc::new(MotionDatabaseReference {
            slot,
            stamp: stamp(view),
        }),
    };
    Some((field, event.source()))
}
