//! What an inspector reads about sprite animators: one row per playback and the
//! history of how they changed. Only an inspected session installs the recorder,
//! and it only reads the animators.

use std::collections::BTreeMap;

use acacia_app::{App, Time};
use acacia_binary::typed_payload;
use acacia_core::playback::{
    PLAYBACK_ROWS_PAYLOAD, PlaybackContribution, PlaybackHandle, PlaybackHistory, PlaybackOwner, PlaybackPhase,
    PlaybackResult, PlaybackRow, SPRITE_PLAYBACK_INSPECTION_DOMAIN,
};
use acacia_core::{AssetId, Resource};
use acacia_ecs::{IncludeInactive, Phase, ScheduleNodeKey, World};
use acacia_inspection::{
    InspectionProvider, InspectionProviderFactory, InspectionRecord, LINKED_INSPECTION_PROVIDERS, history_record,
    identity,
};
use uuid::Uuid;

use crate::animator::Animator2D;

mod preview;

pub use preview::SpriteAnimationPreview;

const RECORD_SYSTEM: &str = "SpriteAnimationInspectionRecord";
const RECORD_KEY: ScheduleNodeKey = ScheduleNodeKey::new(0x4143_414e_494d_3244, 1);

/// Runtime inspection provider for [`Animator2D`] playbacks and playback history.
pub struct SpriteInspectionProvider;

/// Build a [`SpriteInspectionProvider`].
pub fn sprite_inspection_provider() -> Box<dyn InspectionProvider> {
    Box::new(SpriteInspectionProvider)
}

#[acacia_inspection::linkme::distributed_slice(LINKED_INSPECTION_PROVIDERS)]
#[linkme(crate = acacia_inspection::linkme)]
pub(crate) static LINKED_SPRITE_INSPECTION: InspectionProviderFactory =
    InspectionProviderFactory(sprite_inspection_provider);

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
                    payload: typed_payload::encode(PLAYBACK_ROWS_PAYLOAD, &rows).map_err(|error| error.to_string())?,
                })
            })
            .collect::<Result<_, String>>()?;
        records.push(history_record(recorder.history())?);
        Ok(records)
    }
}

/// The latest rows of every sprite animator, by entity, and what happened to
/// them.
#[derive(Debug, Default)]
pub struct SpriteAnimationInspectionRecorder {
    animators: BTreeMap<Uuid, Vec<PlaybackRow>>,
    history: PlaybackHistory,
}

impl Resource for SpriteAnimationInspectionRecorder {}

impl SpriteAnimationInspectionRecorder {
    pub fn animators(&self) -> impl Iterator<Item = (Uuid, &[PlaybackRow])> {
        self.animators.iter().map(|(entity, rows)| (*entity, rows.as_slice()))
    }

    pub fn history(&self) -> &PlaybackHistory {
        &self.history
    }
}

/// Start recording in `app`, after the frame's animators have ticked.
pub fn install_sprite_animation_inspection(app: &mut App) {
    if app.world.get_resource::<SpriteAnimationInspectionRecorder>().is_none() {
        app.add_resource(SpriteAnimationInspectionRecorder::default());
    }
    app.schedule
        .upsert_exclusive_system(Phase::LateUpdate, RECORD_KEY, RECORD_SYSTEM, record_animators);
}

fn record_animators(world: &mut World) {
    let frame = world.get_resource::<Time>().map_or(0, |time| time.frame_count());
    let mut unnamed = Vec::new();
    world.for_each_instance::<Animator2D>(IncludeInactive, |entity, _| unnamed.push(entity));
    for entity in unnamed {
        if world.get_entity_id(entity).is_none() {
            world.assign_id(entity);
        }
    }
    let mut current = BTreeMap::new();
    {
        let world = &*world;
        let recorder = world.resource::<SpriteAnimationInspectionRecorder>();
        world.for_each_instance::<Animator2D>(IncludeInactive, |entity, animator| {
            let Some(id) = world.get_entity_id(entity) else {
                return;
            };
            let previous = recorder.animators.get(&id).map_or(&[][..], Vec::as_slice);
            current.insert(id, read_rows(animator, previous));
        });
    }
    let recorder = world.resource_mut::<SpriteAnimationInspectionRecorder>();
    for (entity, rows) in &current {
        let previous = recorder.animators.get(entity).cloned().unwrap_or_default();
        recorder.history.observe(frame, *entity, &previous, rows);
    }
    let gone: Vec<(Uuid, Vec<PlaybackRow>)> = recorder
        .animators
        .iter()
        .filter(|(entity, _)| !current.contains_key(*entity))
        .map(|(entity, rows)| (*entity, rows.clone()))
        .collect();
    for (entity, rows) in gone {
        recorder.history.observe_gone(frame, entity, &rows);
    }
    recorder.animators = current;
}

/// The animator's rows. A direct play has no handle and no result, but its clip
/// still shows, so it reads as a row of its own under the invalid handle.
fn read_rows(animator: &Animator2D, previous: &[PlaybackRow]) -> Vec<PlaybackRow> {
    let current = animator.current_playback();
    let mut rows: Vec<PlaybackRow> = animator
        .playbacks()
        .entries()
        .map(|entry| {
            let shown = (entry.handle == current).then(|| shown_row(animator, entry.result));
            let before = previous.iter().find(|row| row.handle == entry.handle);
            let last = |read: fn(&PlaybackRow) -> Option<f32>| before.and_then(read);
            let (asset, time, progress, phase) = shown.unwrap_or((
                before.and_then(|row| row.asset),
                last(|row| row.time),
                last(|row| row.progress),
                PlaybackPhase::Ended,
            ));
            PlaybackRow {
                handle: entry.handle,
                owner: entry.owner,
                asset,
                source_node: None,
                time,
                progress,
                phase,
                result: entry.result,
                contribution: entry.contribution,
            }
        })
        .collect();
    rows.extend(animator.playbacks().reclaimed_since(previous));
    if !current.is_valid() && animator.animation().id() != AssetId::NIL {
        let (asset, time, progress, phase) = shown_row(animator, PlaybackResult::Unknown);
        rows.insert(
            0,
            PlaybackRow {
                handle: PlaybackHandle::INVALID,
                owner: PlaybackOwner::NONE,
                asset,
                source_node: None,
                time,
                progress,
                phase,
                result: PlaybackResult::Unknown,
                contribution: PlaybackContribution::Active,
            },
        );
    }
    rows
}

fn shown_row(
    animator: &Animator2D,
    result: PlaybackResult,
) -> (Option<AssetId>, Option<f32>, Option<f32>, PlaybackPhase) {
    let phase = if result.is_terminal() {
        PlaybackPhase::Holding
    } else if animator.is_playing() {
        PlaybackPhase::Playing
    } else {
        PlaybackPhase::Paused
    };
    (
        Some(animator.animation().id()),
        Some(animator.time()),
        animator.progress(),
        phase,
    )
}

#[cfg(test)]
#[path = "tests/inspection.rs"]
mod tests;
