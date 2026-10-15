use super::{Playback, TweenRuntime, playback, preview, session};
use crate::{TweenBindings, TweenClip, TweenError, TweenHandle, handle::PlaybackLease, id::SlotId};
use acacia_ecs::World;
use std::sync::Arc;

pub(crate) fn play(
    world: &mut World,
    clip: &TweenClip,
    bindings: &TweenBindings,
) -> Result<TweenHandle, TweenError> {
    session::ensure_creation_allowed(world)?;
    preview::collect_abandoned(world);
    crate::TweenPlugin::ensure_initialized(world)?;
    world
        .resource_scope::<TweenRuntime, _>(|world, runtime| {
            if !runtime.playbacks.has_space() {
                return Err(TweenError::CapacityExceeded);
            }
            let count = clip.prepared()?.nodes.len();
            if runtime.live_nodes + count > runtime.limits.timeline_nodes as usize {
                return Err(TweenError::CapacityExceeded);
            }
            let duration = if clip.settings().repeat.legs == 0 {
                f64::INFINITY
            } else {
                clip.settings().delay + clip.content_duration() * clip.settings().repeat.legs as f64
            };
            let lease = Arc::new(PlaybackLease::new(
                runtime.session,
                SlotId::INVALID,
                duration,
                clip.settings().time_scale,
                runtime.callback_budget.clone(),
            ));
            let mut storage = runtime.storage.take(count);
            let mut playback = match Playback::compile(
                world,
                clip,
                bindings,
                lease,
                runtime.sequence,
                &mut storage,
            ) {
                Ok(playback) => playback,
                Err(error) => {
                    runtime.storage.restore(storage);
                    return Err(error);
                }
            };
            let admission = (|| {
                preview::check_conflicts(world, &playback)?;
                let is_sequence =
                    matches!(playback.nodes[0].content, playback::NodeContent::Sequence);
                let roots = if is_sequence {
                    runtime.live_sequences
                } else {
                    runtime.active_count() as u32 - runtime.live_sequences
                };
                let limit = if is_sequence {
                    runtime.limits.sequences
                } else {
                    runtime.limits.tweens
                };
                let markers = playback
                    .nodes
                    .iter()
                    .filter(|node| matches!(node.content, playback::NodeContent::Callback(_)))
                    .count();
                let outputs = playback.output_count();
                if roots >= limit || runtime.marker_budget(world) < markers + outputs * 2 + 1 {
                    return Err(TweenError::CapacityExceeded);
                }
                playback.marker_reservations = Some(
                    runtime
                        .callback_budget
                        .reserve((markers + outputs) as u32)?,
                );
                let next_sequence = runtime
                    .sequence
                    .checked_add(1)
                    .ok_or(TweenError::CapacityExceeded)?;
                // Admission reserves a root only. Targets are claimed when their
                // leaf activates; future children cannot replace existing writers.
                playback.prepare_targets(world)?;
                let id = runtime
                    .playbacks
                    .next_id()
                    .ok_or(TweenError::CapacityExceeded)?;
                Ok((id, next_sequence, is_sequence, outputs))
            })();
            let (id, next_sequence, is_sequence, outputs) = match admission {
                Ok(admission) => admission,
                Err(error) => {
                    runtime.storage.recycle(&mut playback);
                    return Err(error);
                }
            };
            Arc::get_mut(&mut playback.lease)
                .expect("an unpublished playback exclusively owns its lease")
                .publish_id(id);
            playback.set_output_owners();
            let lease = playback.lease.clone();
            runtime.live_nodes += playback.nodes.len();
            runtime.live_sequences += u32::from(is_sequence);
            runtime.live_writes += playback.write_capacity();
            runtime.live_outputs += outputs;
            runtime.live_callback_nodes += outputs
                + playback
                    .nodes
                    .iter()
                    .filter(|node| matches!(node.content, playback::NodeContent::Callback(_)))
                    .count();
            runtime.provision(world);
            runtime.ownership.insert(id, &playback);
            runtime
                .domain_order
                .insert(id, clip.settings().clock, clip.settings().update_phase);
            let allocated = runtime
                .playbacks
                .insert(playback)
                .expect("admission checked arena space before publishing");
            debug_assert_eq!(allocated, id);
            runtime.sequence = next_sequence;
            Ok(TweenHandle { lease: Some(lease) })
        })
        .ok_or(TweenError::MissingBinding)?
}
