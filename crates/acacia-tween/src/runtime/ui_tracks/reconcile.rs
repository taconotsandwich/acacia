use std::collections::HashMap;

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::UiElementId;
use acacia_ui_api::action::{UiEventId, UiEventKey, UiEventPhase};
use acacia_ui_api::motion::{
    UiAnimTarget, UiKeyframeTrackInput, UiPropertyBackend, UiPropertyPort, UiTransitionCandidate,
};

use super::{ElementKey, UiAnimationTrack, UiTrackBank, UiTransitionTrack, element_key};

fn is_transition_movement(duration_secs: f32, delay_secs: f32) -> bool {
    duration_secs + delay_secs > 0.0
}

fn take_named(running: &mut [Option<UiAnimationTrack>], name: &str) -> Option<UiAnimationTrack> {
    running
        .iter_mut()
        .find(|slot| slot.as_ref().is_some_and(|track| track.name == name))
        .and_then(Option::take)
}

fn animation_reports(
    track: &UiAnimationTrack,
    backend: &dyn UiPropertyBackend,
    world: &World,
    canvas: Entity,
    element: UiElementId,
    el_key: ElementKey,
    overrides: &HashMap<(ElementKey, UiAnimTarget), usize>,
) -> bool {
    track.tracks.is_empty()
        || track.tracks.iter().any(|curve| {
            !overrides.contains_key(&(el_key, curve.target.clone()))
                && !backend.is_immediate_suppressed(world, canvas, element, &curve.target)
        })
}

impl UiTrackBank {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn reconcile_transitions(
        &mut self,
        world: &mut World,
        canvas: Entity,
        clock: crate::TweenClock,
        element: UiElementId,
        reduced_motion: bool,
        suppressed: &[UiAnimTarget],
        candidates: &[UiTransitionCandidate],
    ) {
        let Some(backend) = world.get_resource::<UiPropertyPort>().map(|port| port.backend()) else {
            return;
        };
        if !self.canvases.contains_key(&canvas) {
            if reduced_motion || candidates.is_empty() {
                return;
            }
            let el_key = element_key(element);
            self.canvases.entry(canvas).or_insert_with(|| super::CanvasTracks {
                clock,
                ..Default::default()
            });
            let canvas_tracks = self.canvases.get_mut(&canvas).expect("inserted");
            let mut active = Vec::new();
            for candidate in candidates {
                if suppressed.contains(&candidate.target) {
                    continue;
                }
                if let (Some(old_val), Some(new_val)) = (&candidate.old_value, &candidate.new_value)
                    && old_val != new_val
                    && is_transition_movement(candidate.duration_secs, candidate.delay_secs)
                {
                    active.push(UiTransitionTrack {
                        target: candidate.target.clone(),
                        event_property: candidate.event_property,
                        start: old_val.clone(),
                        end: new_val.clone(),
                        duration_secs: candidate.duration_secs,
                        delay_secs: candidate.delay_secs,
                        timing: candidate.timing,
                        reversing_adjusted_start: old_val.clone(),
                        reversing_shortening_factor: 1.0,
                        elapsed_since_mount: 0.0,
                        begun: false,
                    });
                }
            }
            if !active.is_empty() {
                canvas_tracks.transitions.insert(el_key, active);
                canvas_tracks.needs_flush_elements.push(element);
            }
            return;
        }
        let el_key = element_key(element);
        let events = &mut self.event_scratch;
        let canvas_tracks = self.canvases.get_mut(&canvas).expect("checked");
        canvas_tracks.clock = clock;

        if reduced_motion {
            if let Some(existing) = canvas_tracks.transitions.remove(&el_key) {
                events.clear();
                for tr in existing {
                    if tr.begun && !suppressed.contains(&tr.target) {
                        let phase = if tr.finished() {
                            UiEventPhase::End
                        } else {
                            UiEventPhase::Cancel
                        };
                        events.push((element, UiEventKey::transition(tr.event_property, phase)));
                    }
                }
                if !events.is_empty() {
                    backend.publish_motion_events(world, canvas, events);
                }
                canvas_tracks.pending_finalize.push(element);
            }
            return;
        }

        let mut existing = canvas_tracks.transitions.remove(&el_key).unwrap_or_default();
        let mut next = Vec::with_capacity(candidates.len().max(existing.len()));
        events.clear();
        let mut removed_any = false;

        let mut idx = 0;
        while idx < existing.len() {
            let target = &existing[idx].target;
            if suppressed.contains(target) || canvas_tracks.timeline_overrides.contains_key(&(el_key, target.clone())) {
                next.push(existing.remove(idx));
            } else {
                idx += 1;
            }
        }

        for candidate in candidates {
            if suppressed.contains(&candidate.target)
                || canvas_tracks
                    .timeline_overrides
                    .contains_key(&(el_key, candidate.target.clone()))
            {
                continue;
            }
            let running = existing
                .iter()
                .position(|tr| tr.target == candidate.target)
                .map(|pos| existing.remove(pos));
            let (Some(old_val), Some(new_val)) = (&candidate.old_value, &candidate.new_value) else {
                if let Some(stopped) = running {
                    removed_any = true;
                    if stopped.begun {
                        let phase = if stopped.finished() {
                            UiEventPhase::End
                        } else {
                            UiEventPhase::Cancel
                        };
                        events.push((element, UiEventKey::transition(stopped.event_property, phase)));
                    }
                }
                continue;
            };

            match running.as_ref() {
                Some(active) if &active.end == new_val => {
                    next.push(running.unwrap());
                    continue;
                }
                None if old_val == new_val => {
                    continue;
                }
                _ => {}
            }

            if !is_transition_movement(candidate.duration_secs, candidate.delay_secs) {
                if let Some(stopped) = running {
                    removed_any = true;
                    if stopped.begun {
                        let phase = if stopped.finished() {
                            UiEventPhase::End
                        } else {
                            UiEventPhase::Cancel
                        };
                        events.push((element, UiEventKey::transition(stopped.event_property, phase)));
                    }
                }
                continue;
            }

            let (start, reversing_adjusted_start, factor) = if let Some(active) = running {
                if active.begun {
                    let phase = if active.finished() {
                        UiEventPhase::End
                    } else {
                        UiEventPhase::Cancel
                    };
                    events.push((element, UiEventKey::transition(active.event_property, phase)));
                }
                let current = active.value_at(active.local_elapsed());
                if &active.reversing_adjusted_start == new_val {
                    (current, active.end.clone(), active.reversing_shortening_factor_now())
                } else {
                    (current.clone(), current, 1.0)
                }
            } else {
                (old_val.clone(), old_val.clone(), 1.0)
            };

            next.push(UiTransitionTrack {
                target: candidate.target.clone(),
                event_property: candidate.event_property,
                start,
                end: new_val.clone(),
                duration_secs: candidate.duration_secs * factor,
                delay_secs: if candidate.delay_secs < 0.0 {
                    candidate.delay_secs * factor
                } else {
                    candidate.delay_secs
                },
                timing: candidate.timing,
                reversing_adjusted_start,
                reversing_shortening_factor: factor,
                elapsed_since_mount: 0.0,
                begun: false,
            });
        }

        for stopped in existing {
            removed_any = true;
            if stopped.begun {
                let phase = if stopped.finished() {
                    UiEventPhase::End
                } else {
                    UiEventPhase::Cancel
                };
                events.push((element, UiEventKey::transition(stopped.event_property, phase)));
            }
        }

        if removed_any {
            canvas_tracks.pending_finalize.push(element);
        }
        if !next.is_empty() {
            canvas_tracks.transitions.insert(el_key, next);
            canvas_tracks.needs_flush_elements.push(element);
        }
        if !events.is_empty() {
            backend.publish_motion_events(world, canvas, events);
        }
    }

    pub(crate) fn reconcile_animations(
        &mut self,
        world: &mut World,
        canvas: Entity,
        clock: crate::TweenClock,
        element: UiElementId,
        reduced_motion: bool,
        inputs: &[UiKeyframeTrackInput],
    ) {
        let Some(backend) = world.get_resource::<UiPropertyPort>().map(|port| port.backend()) else {
            return;
        };
        let el_key = element_key(element);
        let has_existing = self
            .canvases
            .get(&canvas)
            .is_some_and(|c| c.animations.contains_key(&el_key));
        if (inputs.is_empty() || reduced_motion) && !has_existing {
            return;
        }
        self.canvases.entry(canvas).or_insert_with(|| super::CanvasTracks {
            clock,
            ..Default::default()
        });
        let events = &mut self.event_scratch;
        let canvas_tracks = self.canvases.get_mut(&canvas).expect("inserted");
        canvas_tracks.clock = clock;

        let previous = canvas_tracks.animations.remove(&el_key).unwrap_or_default();
        let mut running: Vec<Option<UiAnimationTrack>> = previous.into_iter().map(Some).collect();
        let mut mounted = Vec::with_capacity(if reduced_motion { 0 } else { inputs.len() });

        if !reduced_motion {
            for input in inputs {
                let track = match take_named(&mut running, &input.name) {
                    Some(mut existing) => {
                        existing.tracks = input.tracks.clone();
                        existing.duration_secs = input.duration_secs;
                        existing.delay_secs = input.delay_secs;
                        existing.iteration_count = input.iteration_count;
                        existing.direction = input.direction;
                        existing.fill = input.fill;
                        existing.play_state = input.play_state;
                        existing.timing = input.timing;
                        existing.needs_flush = true;
                        existing
                    }
                    None => UiAnimationTrack {
                        name: input.name.clone(),
                        tracks: input.tracks.clone(),
                        duration_secs: input.duration_secs,
                        delay_secs: input.delay_secs,
                        iteration_count: input.iteration_count,
                        direction: input.direction,
                        fill: input.fill,
                        play_state: input.play_state,
                        timing: input.timing,
                        elapsed_secs: 0.0,
                        settled: false,
                        begun: false,
                        ended: false,
                        needs_flush: true,
                        wrote_last_frame: false,
                        costs_this_tick: false,
                    },
                };
                mounted.push(track);
            }
        }

        let stopped_any = running.iter().any(Option::is_some);
        events.clear();
        for stopped in running.into_iter().flatten() {
            if stopped.underway()
                && animation_reports(
                    &stopped,
                    backend,
                    world,
                    canvas,
                    element,
                    el_key,
                    &canvas_tracks.timeline_overrides,
                )
            {
                let mut key = UiEventKey::animation(&stopped.name, UiEventPhase::Cancel);
                key.id = UiEventId::Animation;
                events.push((element, key));
            }
        }
        if stopped_any {
            canvas_tracks.pending_finalize.push(element);
        }
        if !mounted.is_empty() {
            canvas_tracks.animations.insert(el_key, mounted);
            canvas_tracks.needs_flush_elements.push(element);
        }
        if !events.is_empty() {
            backend.publish_motion_events(world, canvas, events);
        }
    }
}
