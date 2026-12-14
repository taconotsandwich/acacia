use super::{
    ExternalPending, Playback, TweenRuntime,
    playback::{self, Node, NodeContent, TargetFacts},
    preview, session,
    target::{ResolvedTarget, local_transform_passes},
};
use crate::{
    TweenBindings, TweenClip, TweenError, TweenHandle, TweenSettings, capacity::CallbackReservation, clip::ClipContent,
    id::TweenId, target::TransformProperty,
};
use acacia_core::Entity;
use acacia_ecs::World;
use acacia_value::{Value, ValueShape};

fn runtime(world: &mut World) -> &mut TweenRuntime {
    world
        .get_resource_mut::<TweenRuntime>()
        .expect("admission runs on an initialized runtime")
}

/// What the runtime's counts need to know about a root it is admitting.
#[derive(Clone, Copy)]
struct RootCounts {
    is_sequence: bool,
    markers: usize,
    outputs: usize,
}

pub(crate) fn play(world: &mut World, clip: &TweenClip, bindings: &TweenBindings) -> Result<TweenHandle, TweenError> {
    let live = match ready(world) {
        Some(live) => live,
        None => prepare_admission(world)?,
    };
    let templates = &clip.prepared()?.nodes;
    check_node_space(live, templates.len())?;
    let (sequence, previews_open) = (live.sequence, live.previews_open);
    let mut storage = live.storage.take(templates.len());
    let mut playback = Playback::vacant(sequence);
    if let Err(error) = playback.compile(world, templates, bindings, false, &mut storage) {
        runtime(world).storage.restore(storage);
        return Err(error);
    }
    let counts = RootCounts {
        is_sequence: matches!(playback.nodes[0].content, NodeContent::Sequence),
        markers: playback
            .nodes
            .iter()
            .filter(|node| matches!(node.content, NodeContent::Callback(_)))
            .count(),
        outputs: playback.output_count(),
    };
    let claimed = if previews_open {
        preview::check_conflicts(world, &playback)
    } else {
        Ok(())
    }
    .and_then(|()| claim_capacity(world, counts));
    #[cfg(feature = "material")]
    let claimed = claimed.and_then(|reservation| {
        // Admission reserves a root only. Targets are claimed when their leaf
        // activates; future children cannot replace existing writers.
        playback.prepare_targets(world)?;
        Ok(reservation)
    });
    let reservation = match claimed {
        Ok(reservation) => reservation,
        Err(error) => {
            runtime(world).storage.recycle(&mut playback);
            return Err(error);
        }
    };
    let epoch = world.structural_epoch();
    let live = runtime(world);
    let Some((id, slot)) = live.playbacks.emplace() else {
        return Err(TweenError::CapacityExceeded);
    };
    *slot = playback;
    let handle = enter_root(live, epoch, id, counts, reservation);
    reserve_queues(live.provision(), world);
    Ok(handle)
}

/// Readies the runtime for a sequence being built and lends it a node list.
pub(super) fn begin_sequence(world: &mut World) -> Result<Vec<Node>, TweenError> {
    let live = match ready(world) {
        Some(live) => live,
        None => prepare_admission(world)?,
    };
    Ok(live.storage.take_nodes())
}

/// Plays a sequence whose nodes were resolved as they were added. The root takes
/// over that list as it is, so nothing is compiled or copied per node here.
pub(super) fn play_sequence(world: &mut World, nodes: Vec<Node>) -> Result<TweenHandle, TweenError> {
    let facts = TargetFacts::of_nodes(&nodes);
    let epoch = world.structural_epoch();
    let mut live = runtime(world);
    check_node_space(live, nodes.len())?;
    if live.previews_open {
        for node in &nodes {
            if let NodeContent::Leaf { target, .. } = &node.content {
                preview::check_target_conflicts(world, target)?;
            }
        }
        live = runtime(world);
    }
    let counts = RootCounts {
        is_sequence: true,
        markers: 0,
        outputs: facts.outputs,
    };
    let live = if take_headroom(live, counts) {
        live
    } else {
        claim_budget(world, counts)?
    };
    let reservation = reserve_root(live, counts)?;
    #[cfg(feature = "material")]
    let (nodes, live) = if facts.needs_preparing {
        let mut nodes = nodes;
        playback::prepare_targets(&mut nodes, world)?;
        (nodes, runtime(world))
    } else {
        (nodes, live)
    };
    let sequence = live.sequence;
    let storage = live.storage.take_group();
    let Some((id, slot)) = live.playbacks.emplace() else {
        return Err(TweenError::CapacityExceeded);
    };
    slot.place_nodes(sequence, nodes, facts, storage);
    let handle = enter_root(live, epoch, id, counts, reservation);
    reserve_queues(live.provision(), world);
    Ok(handle)
}

/// Plays one animated or waiting node nothing will replay. Its parts go straight
/// into the arena rather than through a playback assembled first and copied in:
/// that copy reads the whole struct back right after it was written field by
/// field, which waits for every older store to reach the cache.
#[inline(always)]
pub(crate) fn play_node(
    world: &mut World,
    content: ClipContent,
    settings: TweenSettings,
    duration: f64,
) -> Result<TweenHandle, TweenError> {
    let live = match ready(world) {
        Some(live) => live,
        None => prepare_admission(world)?,
    };
    check_node_space(live, 1)?;
    let previews_open = live.previews_open;
    match content {
        ClipContent::To {
            target,
            kind,
            from,
            to,
            effect,
            ..
        } => {
            let (target, restore_target, baseline) =
                playback::resolve_leaf(world, target, kind, from.as_ref(), &to, effect, false)?;
            let counts = RootCounts {
                is_sequence: false,
                markers: 0,
                outputs: usize::from(target.output().is_some()),
            };
            if previews_open {
                preview::check_target_conflicts(world, &target)?;
            }
            let reservation = claim_capacity(world, counts)?;
            #[cfg(feature = "material")]
            let (mut target, mut restore_target) = (target, restore_target);
            #[cfg(feature = "material")]
            {
                target.prepare(world)?;
                if let Some(restore_target) = &mut restore_target {
                    restore_target.prepare(world)?;
                }
            }
            let epoch = world.structural_epoch();
            let live = runtime(world);
            let sequence = live.sequence;
            let Some((id, slot)) = live.playbacks.emplace() else {
                return Err(TweenError::CapacityExceeded);
            };
            slot.place_node(
                sequence,
                NodeContent::Leaf {
                    target,
                    restore_target,
                    baseline,
                    from,
                    to,
                    effect,
                },
                settings,
                duration,
            );
            let handle = enter_root(live, epoch, id, counts, reservation);
            reserve_queues(live.provision(), world);
            Ok(handle)
        }
        ClipContent::Delay(_) => {
            let counts = RootCounts {
                is_sequence: false,
                markers: 0,
                outputs: 0,
            };
            let reservation = claim_capacity(world, counts)?;
            let epoch = world.structural_epoch();
            let live = runtime(world);
            let sequence = live.sequence;
            let Some((id, slot)) = live.playbacks.emplace() else {
                return Err(TweenError::CapacityExceeded);
            };
            slot.place_node(sequence, NodeContent::Delay, settings, duration);
            let handle = enter_root(live, epoch, id, counts, reservation);
            reserve_queues(live.provision(), world);
            Ok(handle)
        }
        _ => unreachable!("direct starts only animate or wait"),
    }
}

/// `play_node` for a tween of a local transform property. Entity and property stay
/// scalars until they reach the slot, because a target binding built any earlier
/// gets read back whole on its way there, stalling as a copied playback does.
///
/// It reads the world before fetching the runtime, and fetches that once, because
/// each fetch is a table lookup and all of them were a quarter of a start.
#[allow(clippy::too_many_arguments)]
#[inline(always)]
pub(crate) fn play_local_transform(
    world: &mut World,
    entity: Entity,
    property: TransformProperty,
    kind: ValueShape,
    from: Option<Value>,
    to: Value,
    settings: TweenSettings,
    duration: f64,
) -> Result<TweenHandle, TweenError> {
    let passes = local_transform_passes(world, entity, property, kind);
    let epoch = world.structural_epoch();
    let mut live = match ready(world) {
        Some(live) => live,
        None => prepare_admission(world)?,
    };
    check_node_space(live, 1)?;
    if live.previews_open || !passes {
        if live.previews_open {
            let target = ResolvedTarget::local_transform(entity, property, kind);
            preview::check_target_conflicts(world, &target)?;
        }
        if !passes {
            ResolvedTarget::local_transform(entity, property, kind)
                .validate(world)
                .map_err(|_| TweenError::MissingBinding)?;
        }
        live = runtime(world);
    }
    if from.as_ref().is_some_and(|from| from.shape() != kind) || to.shape() != kind {
        return Err(TweenError::InvalidValue);
    }
    let counts = RootCounts {
        is_sequence: false,
        markers: 0,
        outputs: 0,
    };
    let live = if take_headroom(live, counts) {
        live
    } else {
        claim_budget(world, counts)?
    };
    let reservation = reserve_root(live, counts)?;
    let sequence = live.sequence;
    let Some((id, slot)) = live.playbacks.emplace() else {
        return Err(TweenError::CapacityExceeded);
    };
    slot.place_node(
        sequence,
        NodeContent::Leaf {
            target: ResolvedTarget::local_transform(entity, property, kind),
            restore_target: None,
            // Claiming the leaf captures its real baseline.
            baseline: to.clone(),
            from,
            to,
            effect: None,
        },
        settings,
        duration,
    );
    let handle = enter_root(live, epoch, id, counts, reservation);
    reserve_queues(live.provision(), world);
    Ok(handle)
}

/// The runtime, if a play can go straight on to admitting a root. Apart from the
/// path that can't, so that the common one fetches the runtime only once.
#[inline(always)]
fn ready(world: &mut World) -> Option<&mut TweenRuntime> {
    world
        .get_resource_mut::<TweenRuntime>()
        .filter(|live| live.accepts_plays_directly() && live.playbacks.has_space())
}

/// Starts the runtime if it needs starting, and says why a play can't go ahead.
#[cold]
fn prepare_admission(world: &mut World) -> Result<&mut TweenRuntime, TweenError> {
    session::ensure_creation_allowed(world)?;
    preview::collect_abandoned(world);
    crate::TweenPlugin::ensure_initialized(world)?;
    let live = runtime(world);
    if live.playbacks.has_space() {
        Ok(live)
    } else {
        Err(TweenError::CapacityExceeded)
    }
}

#[inline]
fn check_node_space(live: &TweenRuntime, count: usize) -> Result<(), TweenError> {
    if live.live_nodes + count > live.limits.timeline_nodes as usize {
        Err(TweenError::CapacityExceeded)
    } else {
        Ok(())
    }
}

/// Enters the root just placed in the arena into the runtime's indexes and counts.
#[inline(always)]
fn enter_root(
    live: &mut TweenRuntime,
    epoch: u64,
    id: crate::id::SlotId,
    counts: RootCounts,
    reservation: Option<CallbackReservation>,
) -> TweenHandle {
    let tween_id = TweenId::new(live.session, id);
    let field_epoch = live.field_epoch;
    let playback = live.playbacks.get_mut(id).expect("the root was just placed");
    playback.id = tween_id;
    // Compiling it just checked its targets.
    playback.mark_checked(epoch, field_epoch);
    playback.marker_reservations = reservation;
    live.live_nodes += playback.nodes.len();
    live.live_sequences += u32::from(counts.is_sequence);
    live.live_writes += playback.write_capacity();
    live.live_outputs += counts.outputs;
    live.live_callback_nodes += counts.outputs + counts.markers;
    live.live_field_writers += playback.field_writers;
    live.unguarded_roots += usize::from(!playback.guarded_by_structure);
    live.ownership.insert(playback);
    live.domain_order.insert(id, playback.clock, playback.phase);
    live.schedule_epoch += 1;
    live.reaped_at = None;
    live.sequence += 1;
    TweenHandle::new(tween_id)
}

/// Grows the queues a new root's retirement may need, which only some plays do.
#[inline(always)]
fn reserve_queues(queues: Option<super::budget::QueueReservation>, world: &mut World) {
    if let Some(queues) = queues {
        queues.reserve(world);
    }
}

/// Claims a plain play from what earlier ones banked, if that covers it.
#[inline(always)]
fn take_headroom(live: &mut TweenRuntime, counts: RootCounts) -> bool {
    if counts.markers + counts.outputs == 0 && live.play_headroom > 0 {
        live.play_headroom -= 1;
        true
    } else {
        false
    }
}

#[cold]
fn claim_budget(world: &mut World, counts: RootCounts) -> Result<&mut TweenRuntime, TweenError> {
    let external = ExternalPending::of_exclusive(world);
    let live = runtime(world);
    let needed = counts.markers + counts.outputs * 2 + 1;
    let budget = live.marker_budget_with(external);
    if budget < needed {
        return Err(TweenError::CapacityExceeded);
    }
    // Each plain play after this one takes exactly one more. A callback or
    // preview running can queue more in between, so neither banks any.
    if !live.dispatching && !live.previews_open {
        live.play_headroom = budget - needed;
    }
    Ok(live)
}

#[inline(always)]
fn reserve_root(live: &mut TweenRuntime, counts: RootCounts) -> Result<Option<CallbackReservation>, TweenError> {
    let RootCounts {
        is_sequence,
        markers,
        outputs,
    } = counts;
    let (roots, limit) = if is_sequence {
        (live.live_sequences, live.limits.sequences)
    } else {
        (live.active_count() as u32 - live.live_sequences, live.limits.tweens)
    };
    if roots >= limit || live.sequence == u64::MAX {
        return Err(TweenError::CapacityExceeded);
    }
    if markers + outputs == 0 {
        return Ok(None);
    }
    live.callback_budget.reserve((markers + outputs) as u32).map(Some)
}

#[inline]
fn claim_capacity(world: &mut World, counts: RootCounts) -> Result<Option<CallbackReservation>, TweenError> {
    let live = runtime(world);
    let live = if take_headroom(live, counts) {
        live
    } else {
        claim_budget(world, counts)?
    };
    reserve_root(live, counts)
}
