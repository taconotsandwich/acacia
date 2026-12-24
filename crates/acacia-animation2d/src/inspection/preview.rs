//! One sprite animator running in a world of its own, so an editor can show what a
//! clip does without a Play session. The world holds the animator's entity and
//! nothing else, so stepping it has no gameplay side effect, and time moves only
//! when the owner steps it. The owner brings the clip, so it needs no asset server.

use acacia_app::{App, MinimalPlugins, Time};
use acacia_core::playback::{PlaybackHistoryEntry, PlaybackRow};
use acacia_ecs::{Borrow, Entity, FrameExecution, MutRef};
use acacia_loader::Handle;
use uuid::Uuid;

use super::{SpriteAnimationInspectionRecorder, install_sprite_animation_inspection};
use crate::animator::SpriteAnimator;
use crate::clip::SpriteAnimationClip;
use crate::plugin::add_animator_tick;

/// A running animator and the readings of it. Dropping it ends the run.
pub struct SpriteAnimationPreview {
    app: App,
    entity: Entity,
    id: Uuid,
}

impl std::fmt::Debug for SpriteAnimationPreview {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SpriteAnimationPreview")
            .field("entity", &self.id)
            .field("frame", &self.frame())
            .finish()
    }
}

impl SpriteAnimationPreview {
    /// An animator holding `clip`, stopped at its start.
    pub fn open(clip: Handle<SpriteAnimationClip>) -> Self {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        add_animator_tick(&mut app);
        install_sprite_animation_inspection(&mut app);
        let entity = app.world.spawn();
        let id = app.world.assign_id(entity);
        app.world.add_component(entity, SpriteAnimator::new(clip));
        Self { app, entity, id }
    }

    pub fn frame(&self) -> u64 {
        self.app.world.resource::<Time>().frame_count()
    }

    /// Run one frame, `delta` seconds after the last. A frame of no time moves no
    /// animator and still brings the readings up to what was asked of it.
    pub fn step(&mut self, delta: f32) {
        acacia_app::engine::TimeState::of_mut(&mut self.app.world.resource_mut::<Time>())
            .advance_seconds_before_schedule(delta);
        self.app
            .schedule
            .run_frame(&mut self.app.world, FrameExecution::UpdateOnly);
    }

    pub fn animator(&self) -> Borrow<'_, SpriteAnimator> {
        self.app
            .world
            .get_component::<SpriteAnimator>(self.entity)
            .expect("a preview's entity lives as long as the preview")
    }

    /// The animator, for playing what the preview should show.
    pub fn animator_mut(&mut self) -> MutRef<'_, SpriteAnimator> {
        self.app
            .world
            .get_component_mut::<SpriteAnimator>(self.entity)
            .expect("a preview's entity lives as long as the preview")
    }

    /// The entity the animator runs on.
    pub fn entity(&self) -> Uuid {
        self.id
    }

    /// The animator's playbacks as of the last frame; none before the first.
    pub fn rows(&self) -> Vec<PlaybackRow> {
        self.app
            .world
            .resource::<SpriteAnimationInspectionRecorder>()
            .animators()
            .find(|(entity, _)| *entity == self.id)
            .map_or_else(Vec::new, |(_, rows)| rows.to_vec())
    }

    pub fn history(&self) -> Vec<PlaybackHistoryEntry> {
        self.app
            .world
            .resource::<SpriteAnimationInspectionRecorder>()
            .history()
            .entries()
    }
}

#[cfg(test)]
#[path = "../tests/inspection_preview.rs"]
mod tests;
