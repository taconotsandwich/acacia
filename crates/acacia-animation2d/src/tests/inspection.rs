//! What a reading of a running sprite animator says, taken by the real schedule.

use acacia_app::MinimalPlugins;
use acacia_core::playback::{PlaybackHistoryEntry, PlaybackHistoryEvent};
use acacia_ecs::{Entity, FrameExecution, MutRef};
use acacia_loader::Handle;
use acacia_render2d::sprite_asset::Sprite;

use super::*;
use crate::animator::SpritePlayOptions;
use crate::clip::SpriteAnimationClip;
use crate::plugin::AnimationPlugin2D;
use acacia_animation_core::PlaybackDirection;

/// Every update advances by this binary fraction, so times add up exactly.
const DT: f32 = 0.125;

/// A clip of two quarter-second frames, played `repeat_count` times.
fn clip(repeat_count: u32) -> Handle<SpriteAnimationClip> {
    let handle = Handle::<SpriteAnimationClip>::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&handle));
    assert!(acacia_loader::engine::handle_set_loaded(
        &handle,
        SpriteAnimationClip {
            frames: (0..2).map(|_| Handle::<Sprite>::new(AssetId::new())).collect(),
            frame_offsets: vec![0.0, 0.25, 0.5],
            repeat_count,
            direction: PlaybackDirection::Forward,
        }
    ));
    handle
}

struct Scene {
    app: App,
    entity: Entity,
}

fn scene(start: Handle<SpriteAnimationClip>) -> Scene {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(AnimationPlugin2D);
    install_sprite_animation_inspection(&mut app);
    let entity = app.world.spawn();
    app.world.add_component(entity, SpriteAnimator::new(start));
    Scene { app, entity }
}

impl Scene {
    fn tick(&mut self, count: usize) {
        for _ in 0..count {
            acacia_app::engine::TimeState::of_mut(&mut self.app.world.resource_mut::<Time>())
                .advance_seconds_before_schedule(DT);
            self.app
                .schedule
                .run_frame(&mut self.app.world, FrameExecution::UpdateOnly);
        }
    }

    fn animator(&mut self) -> MutRef<'_, SpriteAnimator> {
        self.app.world.get_component_mut::<SpriteAnimator>(self.entity).unwrap()
    }

    fn play(&mut self, clip: Handle<SpriteAnimationClip>, owner: u64) -> PlaybackHandle {
        self.animator().play_owned_handle(
            clip,
            SpritePlayOptions {
                owner: acacia_core::engine::playback_owner_from_raw(owner),
                ..SpritePlayOptions::default()
            },
        )
    }

    fn rows(&self) -> Vec<PlaybackRow> {
        let id = self.app.world.get_entity_id(self.entity).unwrap();
        let recorder = self.app.world.resource::<SpriteAnimationInspectionRecorder>();
        let found = recorder.animators().find(|(entity, _)| *entity == id);
        found.expect("a reading of the animator").1.to_vec()
    }

    fn row(&self, handle: PlaybackHandle) -> PlaybackRow {
        let rows = self.rows();
        let found = rows.iter().find(|row| row.handle == handle);
        found.expect("a row of the playback").clone()
    }

    fn history(&self) -> Vec<PlaybackHistoryEntry> {
        self.app
            .world
            .resource::<SpriteAnimationInspectionRecorder>()
            .history()
            .entries()
    }

    fn events(&self) -> Vec<PlaybackHistoryEvent> {
        let history = self.history();
        history.into_iter().map(|entry| entry.event).collect()
    }
}

#[test]
fn an_owned_play_reads_its_owner_clip_time_and_result() {
    let first = clip(0);
    let once = clip(1);
    let mut scene = scene(first);
    let handle = scene.play(once.clone(), 9);
    scene.tick(1);

    let row = scene.row(handle);
    assert_eq!(row.owner, acacia_core::engine::playback_owner_from_raw(9));
    assert_eq!(row.asset, Some(once.id()));
    assert_eq!(row.source_node, None);
    assert_eq!(row.time, Some(DT));
    assert_eq!(row.progress, Some(0.25));
    assert_eq!(row.phase, PlaybackPhase::Playing);
    assert_eq!(row.result, PlaybackResult::Active);
    assert_eq!(row.contribution, PlaybackContribution::Active);

    scene.tick(3);
    let row = scene.row(handle);
    assert_eq!(row.phase, PlaybackPhase::Holding);
    assert_eq!(row.result, PlaybackResult::Completed);
    assert_eq!(row.progress, Some(1.0));
    assert_eq!(row.contribution, PlaybackContribution::Active);
}

#[test]
fn a_replaced_play_keeps_what_it_last_showed() {
    let (first, second) = (clip(0), clip(0));
    let mut scene = scene(first.clone());
    let replaced = scene.play(first.clone(), 1);
    scene.tick(1);
    let replacing = scene.play(second.clone(), 2);
    scene.tick(1);

    let row = scene.row(replaced);
    assert_eq!(row.phase, PlaybackPhase::Ended);
    assert_eq!(row.result, PlaybackResult::Interrupted);
    assert_eq!(row.asset, Some(first.id()));
    assert_eq!(row.time, Some(DT));
    assert_eq!(scene.row(replacing).asset, Some(second.id()));
    assert_eq!(scene.row(replacing).phase, PlaybackPhase::Playing);
}

#[test]
fn a_paused_play_reads_as_paused() {
    let first = clip(0);
    let mut scene = scene(first.clone());
    let handle = scene.play(first, 0);
    scene.tick(1);
    scene.animator().pause();
    scene.tick(1);
    assert_eq!(scene.row(handle).phase, PlaybackPhase::Paused);
    assert_eq!(scene.row(handle).result, PlaybackResult::Active);
}

#[test]
fn a_direct_play_reads_under_the_invalid_handle() {
    let first = clip(0);
    let mut scene = scene(first.clone());
    scene.animator().play_handle(first.clone());
    scene.tick(1);

    let rows = scene.rows();
    let [row] = rows.as_slice() else {
        panic!("one row, not {rows:?}");
    };
    assert_eq!(row.handle, PlaybackHandle::INVALID);
    assert_eq!(row.owner, PlaybackOwner::NONE);
    assert_eq!(row.asset, Some(first.id()));
    assert_eq!(row.time, Some(DT));
    assert_eq!(row.phase, PlaybackPhase::Playing);
    assert_eq!(row.result, PlaybackResult::Unknown);

    let owned = scene.play(first.clone(), 0);
    scene.tick(1);
    assert_eq!(
        scene.events(),
        [
            PlaybackHistoryEvent::Started {
                handle: PlaybackHandle::INVALID,
                owner: PlaybackOwner::NONE,
                asset: Some(first.id()),
            },
            PlaybackHistoryEvent::Started {
                handle: owned,
                owner: PlaybackOwner::NONE,
                asset: Some(first.id()),
            },
            PlaybackHistoryEvent::Ended {
                handle: PlaybackHandle::INVALID,
                result: PlaybackResult::Unknown,
            },
        ]
    );
}

#[test]
fn history_tells_how_each_play_went() {
    let (first, once) = (clip(0), clip(1));
    let mut scene = scene(first.clone());
    let replaced = scene.play(first.clone(), 0);
    scene.tick(1);
    let finishing = scene.play(once.clone(), 0);
    scene.tick(5);
    let stopped = scene.play(first.clone(), 0);
    scene.tick(1);
    scene.animator().stop_playback(stopped);
    scene.tick(1);

    let started = |handle, asset: &Handle<SpriteAnimationClip>| PlaybackHistoryEvent::Started {
        handle,
        owner: PlaybackOwner::NONE,
        asset: Some(asset.id()),
    };
    let ended = |handle, result| PlaybackHistoryEvent::Ended { handle, result };
    assert_eq!(
        scene.events(),
        [
            started(replaced, &first),
            ended(replaced, PlaybackResult::Interrupted),
            started(finishing, &once),
            ended(finishing, PlaybackResult::Completed),
            started(stopped, &first),
            ended(stopped, PlaybackResult::Cancelled),
        ]
    );
}

#[test]
fn a_play_its_owner_ended_between_two_readings_tells_how_it_ended() {
    let first = clip(0);
    let mut scene = scene(first.clone());
    let handle = scene.play(first, 9);
    scene.tick(1);
    scene
        .animator()
        .release_owner(acacia_core::engine::playback_owner_from_raw(9));
    scene.tick(1);

    let ended = PlaybackHistoryEvent::Ended {
        handle,
        result: PlaybackResult::Cancelled,
    };
    assert_eq!(scene.events().last(), Some(&ended));
    assert_eq!(scene.row(handle).result, PlaybackResult::Cancelled);
    assert_eq!(scene.row(handle).phase, PlaybackPhase::Ended);

    scene.tick(1);
    assert!(scene.rows().iter().all(|row| row.handle != handle));
    let told = scene.events().iter().filter(|event| **event == ended).count();
    assert_eq!(told, 1);
}

#[test]
fn an_animator_leaving_the_world_tears_its_reading_down() {
    let first = clip(0);
    let mut scene = scene(first.clone());
    let handle = scene.play(first, 0);
    scene.tick(1);
    scene.app.world.despawn(scene.entity);
    scene.tick(1);

    let recorder = scene.app.world.resource::<SpriteAnimationInspectionRecorder>();
    assert_eq!(recorder.animators().count(), 0);
    let events = scene.events();
    assert_eq!(
        events[events.len() - 2..],
        [
            PlaybackHistoryEvent::Ended {
                handle,
                result: PlaybackResult::TargetLost,
            },
            PlaybackHistoryEvent::TornDown,
        ]
    );
}

#[test]
fn a_session_not_prepared_for_inspection_has_nothing_to_report() {
    let world = acacia_ecs::World::new();
    assert_eq!(SpriteInspectionProvider.capture(&world, &[]).unwrap(), Vec::new());
}

#[test]
fn a_sprite_animator_reads_as_its_rows_and_its_start_reaches_the_history() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(AnimationPlugin2D);
    let registry = acacia_inspection::InspectionRegistry::from_world(&app.world);
    let sprites = registry
        .provider(SPRITE_PLAYBACK_INSPECTION_DOMAIN)
        .expect("AnimationPlugin2D must register the sprite inspection provider");
    sprites.prepare(&mut app);

    let clip = clip(1);
    let clip_id = clip.id();
    let entity = app.world.spawn();
    app.world.add_component(entity, SpriteAnimator::new(clip));
    app.run_frame(FrameExecution::UpdateOnly);

    let records = sprites.capture(&app.world, &[]).unwrap();
    assert_eq!(records.len(), 2, "one for the animator and the history");

    let id = app.world.get_entity_id(entity).expect("the recorder named it");
    let record = records
        .iter()
        .find(|record| record.identity.entity == id)
        .expect("a record for entity");
    assert_eq!(record.identity.graph_revision, None);
    let rows: Vec<acacia_core::playback::PlaybackRow> =
        typed_payload::decode(PLAYBACK_ROWS_PAYLOAD, &record.payload).unwrap();
    let [row] = rows.as_slice() else {
        panic!("one row, not {rows:?}");
    };
    assert_eq!(row.handle, ac_handle_invalid());
    assert_eq!(row.asset, Some(clip_id));

    let last = records.last().expect("every answer ends with the history");
    assert_eq!(last.identity.entity, Uuid::nil());
    assert_eq!(last.identity.graph_revision, None);
    let history: Vec<PlaybackHistoryEntry> =
        typed_payload::decode(acacia_core::playback::PLAYBACK_HISTORY_PAYLOAD, &last.payload).unwrap();
    let [entry] = history.as_slice() else {
        panic!("one entry, not {history:?}");
    };
    assert_eq!(entry.entity, record.identity.entity);
    assert_eq!(
        entry.event,
        PlaybackHistoryEvent::Started {
            handle: ac_handle_invalid(),
            owner: PlaybackOwner::NONE,
            asset: Some(clip_id),
        }
    );
}

fn ac_handle_invalid() -> acacia_core::playback::PlaybackHandle {
    acacia_core::playback::PlaybackHandle::INVALID
}
