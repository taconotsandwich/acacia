//! Keeps the latest reading of every animator in a world and the history of how
//! they changed. Only an inspected session installs it.

use std::collections::BTreeMap;

use acacia_app::{App, Time};
use acacia_core::Resource;
use acacia_core::playback::{PlaybackHistory, PlaybackHistoryEvent};
use acacia_ecs::{IncludeInactive, Phase, World};
use acacia_loader::AssetServer;
use uuid::Uuid;

use super::{AnimatorInspection, TransitionInspection};
use crate::components::Animator3D;
use crate::debug::AnimatorDebug3D;
use crate::runtime_plugin::animation_key;

const PREPARE_SYSTEM: &str = "AnimationInspectionPrepare";
const RECORD_SYSTEM: &str = "AnimationInspectionRecord";

/// The latest reading of every animator, by entity, and what happened to them.
#[derive(Debug, Default)]
pub struct AnimationInspectionRecorder {
    animators: BTreeMap<Uuid, AnimatorInspection>,
    history: PlaybackHistory,
}

impl Resource for AnimationInspectionRecorder {}

impl AnimationInspectionRecorder {
    pub fn animators(&self) -> impl Iterator<Item = (Uuid, &AnimatorInspection)> {
        self.animators
            .iter()
            .map(|(entity, inspection)| (*entity, inspection))
    }

    pub fn animator(&self, entity: Uuid) -> Option<&AnimatorInspection> {
        self.animators.get(&entity)
    }

    pub fn history(&self) -> &PlaybackHistory {
        &self.history
    }

    fn absorb(&mut self, frame: u64, current: BTreeMap<Uuid, AnimatorInspection>) {
        for (entity, now) in &current {
            let before = self.animators.get(entity);
            self.history.observe(
                frame,
                *entity,
                before.map_or(&[], |before| before.playbacks.as_slice()),
                &now.playbacks,
            );
            observe_transitions(
                &mut self.history,
                frame,
                *entity,
                before.map_or(&[], |before| before.blending.transitions.as_slice()),
                &now.blending.transitions,
            );
        }
        for (entity, before) in &self.animators {
            if !current.contains_key(entity) {
                self.history.observe_gone(frame, *entity, &before.playbacks);
            }
        }
        self.animators = current;
    }
}

fn observe_transitions(
    history: &mut PlaybackHistory,
    frame: u64,
    entity: Uuid,
    previous: &[TransitionInspection],
    current: &[TransitionInspection],
) {
    for now in current {
        let before = previous.iter().find(|before| before.channel == now.channel);
        let continues = before.is_some_and(|before| {
            before.from_state == now.from_state
                && before.to_state == now.to_state
                && now.progress >= before.progress
        });
        if continues {
            continue;
        }
        let (channel, from, to) = (now.channel, now.from.clone(), now.to.clone());
        let event = if now.interrupted {
            PlaybackHistoryEvent::TransitionInterrupted { channel, from, to }
        } else {
            PlaybackHistoryEvent::TransitionStarted { channel, from, to }
        };
        history.push(frame, entity, event);
    }
    for before in previous {
        if !current.iter().any(|now| now.channel == before.channel) {
            history.push(
                frame,
                entity,
                PlaybackHistoryEvent::TransitionFinished {
                    channel: before.channel,
                    state: before.to.clone(),
                },
            );
        }
    }
}

/// Start recording in `app`, after the frame's animation has run.
pub fn install_animation_inspection(app: &mut App) {
    if app
        .world
        .get_resource::<AnimationInspectionRecorder>()
        .is_none()
    {
        app.add_resource(AnimationInspectionRecorder::default());
    }
    app.schedule.upsert_exclusive_system(
        Phase::EarlyUpdate,
        animation_key(11),
        PREPARE_SYSTEM,
        prepare_animators,
    );
    app.schedule.upsert_exclusive_system(
        Phase::LateUpdate,
        animation_key(10),
        RECORD_SYSTEM,
        record_animators,
    );
    app.schedule
        .configure_set_order(Phase::LateUpdate, "AnimationFrameDemand", RECORD_SYSTEM);
}

/// Give every animator what a reading needs before the frame evaluates it: the
/// record of its evaluations and an identity to report it under.
fn prepare_animators(world: &mut World) {
    let mut animators = Vec::new();
    world.for_each_instance::<Animator3D>(IncludeInactive, |entity, _| animators.push(entity));
    for entity in animators {
        if world.get::<AnimatorDebug3D>(entity).is_none() {
            world.insert(entity, AnimatorDebug3D::default());
        }
        if world.get_entity_id(entity).is_none() {
            world.assign_id(entity);
        }
    }
}

fn record_animators(world: &mut World) {
    prepare_animators(world);
    let frame = world
        .get_resource::<Time>()
        .map_or(0, |time| time.frame_count());
    let mut current = BTreeMap::new();
    {
        let world = &*world;
        let server = world.get_resource::<AssetServer>();
        let recorder = world.resource::<AnimationInspectionRecorder>();
        world.for_each_instance::<Animator3D>(IncludeInactive, |entity, animator| {
            let Some(id) = world.get_entity_id(entity) else {
                return;
            };
            let debug = world.get::<AnimatorDebug3D>(entity);
            let snapshot = debug.as_ref().and_then(|debug| debug.snapshot());
            current.insert(
                id,
                AnimatorInspection::read(
                    animator,
                    snapshot,
                    server.as_deref(),
                    recorder.animators.get(&id),
                ),
            );
        });
    }
    world
        .resource_mut::<AnimationInspectionRecorder>()
        .absorb(frame, current);
}
