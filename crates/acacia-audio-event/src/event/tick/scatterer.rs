use super::EventTick;
use crate::{event::AudioEvents, event::EventInstance};
use acacia_audio_core::AudioError;
use acacia_audio_device::SelectionMode;
use acacia_audio_mixer::event::AudioEventId;

impl AudioEvents {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn update_scatterer(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
        clips: &[String],
        (min, max): (f32, f32),
        spread: f32,
        count: u32,
    ) -> Result<(), AudioError> {
        let Some(controls) = self.prepare_spawn(id, instance, tick, count)? else {
            return Ok(());
        };
        for _ in 0..64 {
            if !instance.spawn_due(count) {
                break;
            }
            if instance.pending_clip.is_none() {
                let selection = self.selections.prepare(
                    &instance.definition.name,
                    SelectionMode::Random,
                    clips.len(),
                    &self.memory,
                )?;
                let angle = self.random.unit() * std::f32::consts::TAU;
                let radius = self.random.unit().sqrt() * spread;
                instance.pending_offset =
                    glam::Vec3::new(angle.cos() * radius, 0.0, angle.sin() * radius);
                let path =
                    &clips[selection.choose(SelectionMode::Random, clips.len(), &mut self.random)];
                instance.pending_clip = Some((tick.resolve_clip)(path)?);
            }
            let Some(clip) = instance.loaded_pending_clip()? else {
                break;
            };
            self.spawn_voice(instance, tick, &controls, &clip, false)?;
            instance.pending_clip = None;
            instance.next_spawn += f64::from(min + (max - min) * self.random.unit());
        }
        self.finish_when_spawned(id, instance, count);
        Ok(())
    }
}
