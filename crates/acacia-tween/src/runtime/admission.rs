use super::{
    ExternalPending, Playback, TweenRuntime,
    playback::{self, Node, NodeContent},
    preview, session,
    target::{ResolvedTarget, local_transform_passes},
};
use crate::{
    TweenBindings, TweenClip, TweenError, TweenHandle, TweenSettings, TweenValue, TweenValueKind,
    capacity::CallbackReservation, clip::ClipContent, id::TweenId, target::TransformProperty,
};
use acacia_core::Entity;
use acacia_ecs::World;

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

pub(crate) fn play(
    world: &mut World,
    clip: &TweenClip,
    bindings: &TweenBindings,
) -> Result<TweenHandle, TweenError> {
    prepare_admission(world)?;
    let templates = &clip.prepared()?.nodes;
    let live = runtime(world);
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
    .and_then(|()| claim_capacity(world, counts))
    .and_then(|reservation| {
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
    let live = runtime(world);
    let Some((id, slot)) = live.playbacks.emplace() else {
        return Err(TweenError::CapacityExceeded);
    };
    *slot = playback;
    enter_root(world, id, counts, reservation)
}

/// Readies the runtime for a sequence being built and lends it a node list.
pub(super) fn begin_sequence(world: &mut World) -> Result<Vec<Node>, TweenError> {
    prepare_admission(world)?;
    Ok(runtime(world).storage.take_nodes())
}

/// Plays a sequence whose nodes were resolved as they were added. The root takes
/// over that list as it is, so nothing is compiled or copied per node here.
pub(super) fn play_sequence(
    world: &mut World,
    mut nodes: Vec<Node>,
) -> Result<TweenHandle, TweenError> {
    let live = runtime(world);
    check_node_space(live, nodes.len())?;
    if live.previews_open {
        for node in &nodes {
            if let NodeContent::Leaf { target, .. } = &node.content {
                preview::check_target_conflicts(world, target)?;
            }
        }
    }
    let counts = RootCounts {
        is_sequence: true,
        markers: 0,
        outputs: playback::output_count(&nodes),
    };
    let reservation = claim_capacity(world, counts)?;
    playback::prepare_targets(&mut nodes, world)?;
    let live = runtime(world);
    let sequence = live.sequence;
    let storage = live.storage.take_group();
    let Some((id, slot)) = live.playbacks.emplace() else {
        return Err(TweenError::CapacityExceeded);
    };
    slot.place_nodes(sequence, nodes, storage);
    enter_root(world, id, counts, reservation)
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
    prepare_admission(world)?;
    let live = runtime(world);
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
            let (mut target, mut restore_target, baseline) =
                playback::resolve_leaf(world, target, kind, from, to, effect, false)?;
            let counts = RootCounts {
                is_sequence: false,
                markers: 0,
                outputs: usize::from(target.output().is_some()),
            };
            if previews_open {
                preview::check_target_conflicts(world, &target)?;
            }
            let reservation = claim_capacity(world, counts)?;
            target.prepare(world)?;
            if let Some(restore_target) = &mut restore_target {
                restore_target.prepare(world)?;
            }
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
            enter_root(world, id, counts, reservation)
        }
        ClipContent::Delay(_) => {
            let counts = RootCounts {
                is_sequence: false,
                markers: 0,
                outputs: 0,
            };
            let reservation = claim_capacity(world, counts)?;
            let live = runtime(world);
            let sequence = live.sequence;
            let Some((id, slot)) = live.playbacks.emplace() else {
                return Err(TweenError::CapacityExceeded);
            };
            slot.place_node(sequence, NodeContent::Delay, settings, duration);
            enter_root(world, id, counts, reservation)
        }
        _ => unreachable!("direct starts only animate or wait"),
    }
}

/// `play_node` for a tween of a local transform property. Entity and property stay
/// scalars until they reach the slot, because a target binding built any earlier
/// gets read back whole on its way there, stalling as a copied playback does.
#[allow(clippy::too_many_arguments)]
#[inline(always)]
pub(crate) fn play_local_transform(
    world: &mut World,
    entity: Entity,
    property: TransformProperty,
    kind: TweenValueKind,
    from: Option<TweenValue>,
    to: TweenValue,
    settings: TweenSettings,
    duration: f64,
) -> Result<TweenHandle, TweenError> {
    prepare_admission(world)?;
    let live = runtime(world);
    check_node_space(live, 1)?;
    if live.previews_open {
        let target = ResolvedTarget::local_transform(entity, property, kind);
        preview::check_target_conflicts(world, &target)?;
    }
    if !local_transform_passes(world, entity, property, kind) {
        ResolvedTarget::local_transform(entity, property, kind)
            .validate(world)
            .map_err(|_| TweenError::MissingBinding)?;
    }
    if from.is_some_and(|from| from.kind() != kind) || to.kind() != kind {
        return Err(TweenError::InvalidValue);
    }
    let counts = RootCounts {
        is_sequence: false,
        markers: 0,
        outputs: 0,
    };
    let reservation = claim_capacity(world, counts)?;
    let live = runtime(world);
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
            baseline: to,
            from,
            to,
            effect: None,
        },
        settings,
        duration,
    );
    enter_root(world, id, counts, reservation)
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
    world: &mut World,
    id: crate::id::SlotId,
    counts: RootCounts,
    reservation: Option<CallbackReservation>,
) -> Result<TweenHandle, TweenError> {
    let epoch = world.structural_epoch();
    let live = runtime(world);
    let tween_id = TweenId::new(live.session, id);
    let field_epoch = live.field_epoch;
    let playback = live
        .playbacks
        .get_mut(id)
        .expect("the root was just placed");
    playback.id = tween_id;
    // Compiling it just checked its targets.
    playback.mark_checked(epoch, field_epoch);
    playback.marker_reservations = reservation;
    playback.set_output_owners();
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
    if let Some(queues) = live.provision() {
        queues.reserve(world);
    }
    Ok(TweenHandle::new(tween_id))
}

#[inline]
fn claim_capacity(
    world: &mut World,
    counts: RootCounts,
) -> Result<Option<CallbackReservation>, TweenError> {
    let RootCounts {
        is_sequence,
        markers,
        outputs,
    } = counts;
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
    if roots >= limit || live.sequence == u64::MAX {
        return Err(TweenError::CapacityExceeded);
    }
    if plain {
        return Ok(None);
    }
    live.callback_budget
        .reserve((markers + outputs) as u32)
        .map(Some)
}
