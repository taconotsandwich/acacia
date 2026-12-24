use acacia_ecs::world::World;

use super::Tween;
use crate::{error::TweenError, handle::TweenHandle, lifecycle::TweenOutcome};

pub enum Control {
    Pause,
    Resume,
    Terminate(TweenOutcome),
    Complete,
    Seek(f64),
    TimeScale(f64),
}

/// Seeks `handle` to `progress` of its whole duration.
pub(crate) fn set_progress(world: &mut World, handle: &TweenHandle, progress: f64) -> Result<(), TweenError> {
    crate::handle::check_progress(progress)?;
    if !handle.id().is_valid() {
        return Err(TweenError::InvalidHandle);
    }
    let Some(snapshot) = super::snapshot(world, handle.id()) else {
        return Ok(());
    };
    if !snapshot.duration.is_finite() {
        return Err(TweenError::InvalidTime);
    }
    control(world, handle, Control::Seek(snapshot.duration * progress))
}

pub fn control(world: &mut World, handle: &TweenHandle, control: Control) -> Result<(), TweenError> {
    let id = handle.id();
    if !id.is_valid() {
        return Err(TweenError::InvalidHandle);
    }
    let slot = id.slot;
    world
        .resource_scope::<Tween, _>(|world, mut runtime| {
            // A retired playback has nothing left to control.
            if runtime
                .live(id)
                .is_none_or(|playback| playback.current_snapshot().result.is_some())
            {
                return Ok(());
            }
            if matches!(control, Control::Seek(_) | Control::Complete) {
                let outputs = runtime
                    .playbacks
                    .get(slot)
                    .ok_or(TweenError::InvalidHandle)?
                    .new_outputs(&runtime.outputs);
                runtime.require_output_space(world, outputs)?;
            }
            let runtime = &mut *runtime;
            runtime.schedule_epoch += 1;
            runtime.play_headroom = 0;
            let through = match control {
                Control::Seek(seconds) => Some(seconds),
                Control::Complete => {
                    let marker_budget = runtime.marker_budget(world);
                    let playback = runtime.playbacks.get_mut(slot).ok_or(TweenError::InvalidHandle)?;
                    Some(playback.prepare_completion(marker_budget)?)
                }
                _ => None,
            };
            if let Some(through) = through
                && !runtime.claim(world, slot, through, None)
            {
                runtime.flush_endings();
                return Ok(());
            }
            let playback = runtime.playbacks.get_mut(slot).ok_or(TweenError::InvalidHandle)?;
            let outcome = match control {
                Control::Pause => {
                    playback.paused = true;
                    None
                }
                Control::Resume => {
                    playback.paused = false;
                    None
                }
                Control::TimeScale(scale) => {
                    playback.time_scale = scale;
                    None
                }
                Control::Terminate(outcome) => Some(outcome),
                Control::Seek(seconds) => match playback.evaluate(world, &mut runtime.outputs, seconds, true) {
                    Ok(_) => {
                        playback.skip_callbacks_through(playback.elapsed);
                        None
                    }
                    Err(outcome) => Some(outcome),
                },
                Control::Complete => {
                    let previous = playback.elapsed;
                    let first = !playback.started;
                    let duration = playback.duration();
                    match playback.evaluate(world, &mut runtime.outputs, duration, false) {
                        Ok(_) => {
                            runtime.scheduled.clear();
                            playback.collect_callbacks(previous, duration, first, &mut runtime.scheduled);
                            runtime.scheduled.sort_unstable_by(|a, b| {
                                a.at.total_cmp(&b.at)
                                    .then_with(|| a.root_order.cmp(&b.root_order))
                                    .then_with(|| a.order.cmp(&b.order))
                            });
                            runtime
                                .callbacks
                                .extend(runtime.scheduled.drain(..).map(|event| event.notification));
                            Some(TweenOutcome::Completed)
                        }
                        Err(outcome) => Some(outcome),
                    }
                }
            };
            playback.update_snapshot();
            let fields_written = playback.field_writers != 0;
            if let Some(outcome) = outcome {
                runtime.retire(world, slot, outcome);
            }
            runtime.note_field_writes(fields_written);
            runtime.flush_endings();
            Ok(())
        })
        .unwrap_or(Ok(()))
}
