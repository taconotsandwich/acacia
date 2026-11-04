use super::{
    ExternalPending, Playback, TweenRuntime, definition::PreparedNode, playback, preview, session,
};
use crate::{TweenBindings, TweenClip, TweenError, TweenHandle, id::TweenId};
use acacia_ecs::World;

fn runtime(world: &mut World) -> &mut TweenRuntime {
    world
        .get_resource_mut::<TweenRuntime>()
        .expect("admission runs on an initialized runtime")
}

pub(crate) fn play(
    world: &mut World,
    clip: &TweenClip,
    bindings: &TweenBindings,
) -> Result<TweenHandle, TweenError> {
    prepare_admission(world)?;
    admit_nodes(world, &clip.prepared()?.nodes, bindings)
}

pub(crate) fn play_node(world: &mut World, node: &PreparedNode) -> Result<TweenHandle, TweenError> {
    prepare_admission(world)?;
    admit_nodes(world, core::slice::from_ref(node), TweenBindings::empty())
}

#[inline]
fn prepare_admission(world: &mut World) -> Result<(), TweenError> {
    let ready = world
        .get_resource_mut::<TweenRuntime>()
        .filter(|live| live.accepts_plays_directly());
    let has_space = match ready {
        Some(live) => live.playbacks.has_space(),
        None => {
            session::ensure_creation_allowed(world)?;
            preview::collect_abandoned(world);
            crate::TweenPlugin::ensure_initialized(world)?;
            runtime(world).playbacks.has_space()
        }
    };
    if has_space {
        Ok(())
    } else {
        Err(TweenError::CapacityExceeded)
    }
}

#[inline(always)]
fn admit_nodes(
    world: &mut World,
    templates: &[PreparedNode],
    bindings: &TweenBindings,
) -> Result<TweenHandle, TweenError> {
    let live = runtime(world);
    let count = templates.len();
    if live.live_nodes + count > live.limits.timeline_nodes as usize {
        return Err(TweenError::CapacityExceeded);
    }
    let (sequence, previews_open) = (live.sequence, live.previews_open);
    let mut storage = live.storage.take(count);
    let mut playback = Playback::vacant(sequence);
    if let Err(error) = playback.compile(world, templates, bindings, false, &mut storage) {
        runtime(world).storage.restore(storage);
        return Err(error);
    }
    let is_sequence = matches!(playback.nodes[0].content, playback::NodeContent::Sequence);
    let markers = playback
        .nodes
        .iter()
        .filter(|node| matches!(node.content, playback::NodeContent::Callback(_)))
        .count();
    let outputs = playback.output_count();
    if previews_open {
        if let Err(error) = preview::check_conflicts(world, &playback) {
            runtime(world).storage.recycle(&mut playback);
            return Err(error);
        }
    }
    if let Err(error) = claim_capacity(world, &mut playback, is_sequence, markers, outputs) {
        runtime(world).storage.recycle(&mut playback);
        return Err(error);
    }
    let live = runtime(world);
    let Some(id) = live.playbacks.next_id() else {
        live.storage.recycle(&mut playback);
        return Err(TweenError::CapacityExceeded);
    };
    let tween_id = TweenId::new(live.session, id);
    playback.id = tween_id;
    playback.set_output_owners();
    live.live_nodes += playback.nodes.len();
    live.live_sequences += u32::from(is_sequence);
    live.live_writes += playback.write_capacity();
    live.live_outputs += outputs;
    live.live_callback_nodes += outputs + markers;
    live.live_field_writers += playback.field_writers;
    let queues = live.provision();
    live.ownership.insert(&mut playback);
    live.domain_order.insert(id, playback.clock, playback.phase);
    live.schedule_epoch += 1;
    live.reaped_at = None;
    live.unguarded_roots += usize::from(!playback.guarded_by_structure);
    let allocated = live
        .playbacks
        .insert(playback)
        .expect("admission checked arena space before publishing");
    debug_assert_eq!(allocated, id);
    live.sequence += 1;
    if let Some(queues) = queues {
        queues.reserve(world);
    }
    Ok(TweenHandle::new(tween_id))
}

#[inline]
fn claim_capacity(
    world: &mut World,
    playback: &mut Playback,
    is_sequence: bool,
    markers: usize,
    outputs: usize,
) -> Result<(), TweenError> {
    let live = runtime(world);
    let plain = markers + outputs == 0;
    if plain && live.play_headroom > 0 {
        live.play_headroom -= 1;
    } else {
        let external = ExternalPending::of_exclusive(world);
        let live = runtime(world);
        let needed = markers + outputs * 2 + 1;
        let budget = live.marker_budget_with(external);
        if budget < needed {
            return Err(TweenError::CapacityExceeded);
        }
        // Each plain play after this one takes exactly one more. A callback or
        // preview running can queue more in between, so neither banks any.
        if !live.dispatching && !live.previews_open {
            live.play_headroom = budget - needed;
        }
    }
    let live = runtime(world);
    let (roots, limit) = if is_sequence {
        (live.live_sequences, live.limits.sequences)
    } else {
        (
            live.active_count() as u32 - live.live_sequences,
            live.limits.tweens,
        )
    };
    if roots >= limit {
        return Err(TweenError::CapacityExceeded);
    }
    if markers + outputs != 0 {
        playback.marker_reservations =
            Some(live.callback_budget.reserve((markers + outputs) as u32)?);
    }
    if live.sequence == u64::MAX {
        return Err(TweenError::CapacityExceeded);
    }
    // Admission reserves a root only. Targets are claimed when their leaf
    // activates; future children cannot replace existing writers.
    playback.prepare_targets(world)
}
