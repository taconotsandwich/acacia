use super::{
    ExternalPending, Playback, TweenRuntime, definition::PreparedNode, playback, preview, session,
};
use crate::{
    TweenBindings, TweenClip, TweenError, TweenHandle,
    id::{SlotId, TweenId},
};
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

pub(crate) fn play_node(world: &mut World, node: PreparedNode) -> Result<TweenHandle, TweenError> {
    prepare_admission(world)?;
    admit_nodes(world, core::slice::from_ref(&node), TweenBindings::empty())
}

fn prepare_admission(world: &mut World) -> Result<(), TweenError> {
    session::ensure_creation_allowed(world)?;
    preview::collect_abandoned(world);
    crate::TweenPlugin::ensure_initialized(world)?;
    if runtime(world).playbacks.has_space() {
        Ok(())
    } else {
        Err(TweenError::CapacityExceeded)
    }
}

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
    let sequence = live.sequence;
    let mut storage = live.storage.take(count);
    let mut playback = match Playback::compile(world, templates, bindings, sequence, &mut storage) {
        Ok(playback) => playback,
        Err(error) => {
            runtime(world).storage.restore(storage);
            return Err(error);
        }
    };
    let Admission {
        id,
        next_sequence,
        is_sequence,
        outputs,
        markers,
    } = match admit(world, &mut playback) {
        Ok(admission) => admission,
        Err(error) => {
            runtime(world).storage.recycle(&mut playback);
            return Err(error);
        }
    };
    let live = runtime(world);
    let tween_id = TweenId::new(live.session, id);
    playback.id = tween_id;
    playback.set_output_owners();
    live.live_nodes += playback.nodes.len();
    live.live_sequences += u32::from(is_sequence);
    live.live_writes += playback.write_capacity();
    live.live_outputs += outputs;
    live.live_callback_nodes += outputs + markers;
    let queues = live.provision();
    live.ownership.insert(id, &playback);
    live.domain_order.insert(id, playback.clock, playback.phase);
    let allocated = live
        .playbacks
        .insert(playback)
        .expect("admission checked arena space before publishing");
    debug_assert_eq!(allocated, id);
    live.sequence = next_sequence;
    if let Some(queues) = queues {
        queues.reserve(world);
    }
    Ok(TweenHandle::new(tween_id))
}

struct Admission {
    id: SlotId,
    next_sequence: u64,
    is_sequence: bool,
    outputs: usize,
    markers: usize,
}

fn admit(world: &mut World, playback: &mut Playback) -> Result<Admission, TweenError> {
    preview::check_conflicts(world, playback)?;
    let is_sequence = matches!(playback.nodes[0].content, playback::NodeContent::Sequence);
    let markers = playback
        .nodes
        .iter()
        .filter(|node| matches!(node.content, playback::NodeContent::Callback(_)))
        .count();
    let outputs = playback.output_count();
    let external = ExternalPending::of_exclusive(world);
    let live = runtime(world);
    let (roots, limit) = if is_sequence {
        (live.live_sequences, live.limits.sequences)
    } else {
        (
            live.active_count() as u32 - live.live_sequences,
            live.limits.tweens,
        )
    };
    if roots >= limit || live.marker_budget_with(external) < markers + outputs * 2 + 1 {
        return Err(TweenError::CapacityExceeded);
    }
    playback.marker_reservations = Some(live.callback_budget.reserve((markers + outputs) as u32)?);
    let next_sequence = live
        .sequence
        .checked_add(1)
        .ok_or(TweenError::CapacityExceeded)?;
    // Admission reserves a root only. Targets are claimed when their leaf
    // activates; future children cannot replace existing writers.
    playback.prepare_targets(world)?;
    let id = runtime(world)
        .playbacks
        .next_id()
        .ok_or(TweenError::CapacityExceeded)?;
    Ok(Admission {
        id,
        next_sequence,
        is_sequence,
        outputs,
        markers,
    })
}
