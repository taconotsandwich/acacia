//! What a running Play session tells the editor about its animators. Each provider records from
//! the start of a session and answers with the latest reading: one record per animator and one,
//! under the nil entity, for the history. Each registers with the slice when its package is in
//! this image.

#[cfg(feature = "editor-package-acacia-animation2d")]
use acacia_animation2d::inspection::{
    SpriteAnimationInspectionRecorder, install_sprite_animation_inspection,
};
#[cfg(feature = "editor-package-acacia-animation3d")]
use acacia_animation3d::inspection::{
    ANIMATION3D_INSPECTION_DOMAIN, ANIMATOR_INSPECTION_PAYLOAD, AnimationInspectionRecorder,
    install_animation_inspection,
};
use acacia_app::App;
use acacia_binary::typed_payload;
use acacia_core::playback::{PLAYBACK_HISTORY_PAYLOAD, PlaybackHistory};
#[cfg(feature = "editor-package-acacia-animation2d")]
use acacia_core::playback::{PLAYBACK_ROWS_PAYLOAD, SPRITE_PLAYBACK_INSPECTION_DOMAIN};
use acacia_ecs::World;
use acacia_editor_play::{GraphRevision, InspectionIdentity, InspectionRecord};
use uuid::Uuid;

use super::{INSPECTION_PROVIDERS, InspectionProvider};

#[cfg(feature = "editor-package-acacia-animation3d")]
#[linkme::distributed_slice(INSPECTION_PROVIDERS)]
static LINKED_ANIMATORS: fn() -> Box<dyn InspectionProvider> = linked_animators;

#[cfg(feature = "editor-package-acacia-animation2d")]
#[linkme::distributed_slice(INSPECTION_PROVIDERS)]
static LINKED_SPRITES: fn() -> Box<dyn InspectionProvider> = linked_sprites;

#[cfg(feature = "editor-package-acacia-animation3d")]
fn linked_animators() -> Box<dyn InspectionProvider> {
    Box::new(AnimatorInspectionProvider)
}

#[cfg(feature = "editor-package-acacia-animation2d")]
fn linked_sprites() -> Box<dyn InspectionProvider> {
    Box::new(SpriteInspectionProvider)
}

fn identity(entity: Uuid, graph_revision: Option<GraphRevision>) -> InspectionIdentity {
    InspectionIdentity {
        entity,
        graph_revision,
        execution: None,
        source_node: None,
    }
}

fn history_record(history: &PlaybackHistory) -> Result<InspectionRecord, String> {
    Ok(InspectionRecord {
        identity: identity(Uuid::nil(), None),
        payload: typed_payload::encode(PLAYBACK_HISTORY_PAYLOAD, &history.entries())
            .map_err(|error| error.to_string())?,
    })
}

#[cfg(feature = "editor-package-acacia-animation3d")]
struct AnimatorInspectionProvider;

#[cfg(feature = "editor-package-acacia-animation3d")]
impl InspectionProvider for AnimatorInspectionProvider {
    fn domain(&self) -> &str {
        ANIMATION3D_INSPECTION_DOMAIN
    }

    fn prepare(&self, app: &mut App) {
        install_animation_inspection(app);
    }

    fn capture(&self, world: &World, _query: &[u8]) -> Result<Vec<InspectionRecord>, String> {
        let Some(recorder) = world.get_resource::<AnimationInspectionRecorder>() else {
            return Ok(Vec::new());
        };
        let mut records: Vec<InspectionRecord> = recorder
            .animators()
            .map(|(entity, inspection)| {
                let revision = inspection.graph_revision.map(|revision| GraphRevision {
                    graph: inspection.graph.uuid(),
                    revision,
                });
                Ok(InspectionRecord {
                    identity: identity(entity, revision),
                    payload: typed_payload::encode(ANIMATOR_INSPECTION_PAYLOAD, inspection)
                        .map_err(|error| error.to_string())?,
                })
            })
            .collect::<Result<_, String>>()?;
        records.push(history_record(recorder.history())?);
        Ok(records)
    }
}

#[cfg(feature = "editor-package-acacia-animation2d")]
struct SpriteInspectionProvider;

#[cfg(feature = "editor-package-acacia-animation2d")]
impl InspectionProvider for SpriteInspectionProvider {
    fn domain(&self) -> &str {
        SPRITE_PLAYBACK_INSPECTION_DOMAIN
    }

    fn prepare(&self, app: &mut App) {
        install_sprite_animation_inspection(app);
    }

    fn capture(&self, world: &World, _query: &[u8]) -> Result<Vec<InspectionRecord>, String> {
        let Some(recorder) = world.get_resource::<SpriteAnimationInspectionRecorder>() else {
            return Ok(Vec::new());
        };
        let mut records: Vec<InspectionRecord> = recorder
            .animators()
            .map(|(entity, rows)| {
                Ok(InspectionRecord {
                    identity: identity(entity, None),
                    payload: typed_payload::encode(PLAYBACK_ROWS_PAYLOAD, &rows)
                        .map_err(|error| error.to_string())?,
                })
            })
            .collect::<Result<_, String>>()?;
        records.push(history_record(recorder.history())?);
        Ok(records)
    }
}
