use acacia_core::Entity;
use acacia_ecs::transform3d::{GlobalTransform3D, LocalTransform3D};
use acacia_ecs::world::World;

/// Upper bound on the ancestor walk. The chain is normally a handful of nodes;
/// this only exists so a transient overlay-induced cycle or a pathologically
/// deep hierarchy stops the overlay recompute instead of looping forever. It is
/// generous relative to any real scene hierarchy.
const MAX_ANCESTOR_WALK: usize = 4096;

/// Resolve `entity`'s 3D transform parent for the same-frame read-through: a
/// pending reparent (parent overlay) wins over the live `Parent` component.
/// Mirrors `acacia_entity_get_parent`'s precedence so the walk follows the
/// hierarchy the frame's writes are building, not the start-of-phase one. A
/// parent with no 3D transform, live or pending (a general node), is no
/// transform parent: propagation makes its child a root.
#[inline]
fn overlaid_parent(world: &World, entity: Entity) -> Option<Entity> {
    crate::script_commands::overlay_get_parent(entity)
        .unwrap_or_else(|| {
            world
                .get_component::<acacia_ecs::hierarchy::Parent>(entity)
                .map(|p| p.0)
        })
        .filter(|&parent| {
            world.get_component::<LocalTransform3D>(parent).is_some()
                || world.get_component::<GlobalTransform3D>(parent).is_some()
                || crate::script_commands::overlay_get(parent).is_some()
        })
}

/// `true` when `entity` carries any pending transform or parent overlay this
/// frame — i.e. a same-frame script write that propagation has not yet applied.
#[inline]
fn entity_is_overlay_dirty(entity: Entity) -> bool {
    crate::script_commands::overlay_get(entity).is_some()
        || crate::script_commands::overlay_get_parent(entity).is_some()
}

/// The overlaid local transform of `entity`: overlay fields merged over the live
/// `LocalTransform3D` (or identity if the entity somehow lacks a live local).
#[inline]
fn overlaid_local(world: &World, entity: Entity) -> LocalTransform3D {
    let mut local = world
        .get_component::<LocalTransform3D>(entity)
        .map(|value| *value)
        .unwrap_or_else(LocalTransform3D::identity);
    if let Some(pending) = crate::script_commands::overlay_get(entity) {
        if let Some(p) = pending.position {
            local.position = p;
        }
        if let Some(r) = pending.rotation {
            local.rotation = r;
        }
        if let Some(s) = pending.scale {
            local.scale = s;
        }
    }
    local
}

/// Read-through world transform for the global-space getters.
///
/// During deferred dispatch a script's writes are recorded in the local
/// transform overlay (see [`acacia_entity_set_position_3d`] /
/// [`acacia_entity_set_transform_3d`]) and the parent overlay (pending
/// reparents). The world-space getters (`GlobalTransform3D`) are otherwise only
/// refreshed by transform propagation, which runs in a later phase, so without
/// this they would return the start-of-phase (stale) world value within the
/// same frame.
///
/// This recomputes `entity`'s world transform so it reflects every same-frame
/// overlay write on `entity` AND on every ancestor of `entity` — transform field
/// writes and pending reparents alike — exactly as propagation will at flush:
///
/// 1. Walk up from `entity` using overlay-parent-then-live-parent at each step
///    (a pending reparent changes the chain itself), recording the chain.
/// 2. Find the HIGHEST ancestor in the chain carrying any pending transform or
///    parent overlay. Above it, the live `GlobalTransform3D` is valid (nothing
///    was script-written there this frame).
/// 3. Take that ancestor's parent's live global as the base (identity for a
///    root), then recombine downward through each chain entity's overlaid local
///    via [`GlobalTransform3D::combined_with_local`] — the same affine
///    composition, in the same order, that propagation uses. Same-frame reads
///    therefore agree bit-for-bit with the post-flush propagated globals.
///
/// Fast paths: the getters skip this entirely when the overlay holds no pending
/// transform/parent writes at all (see
/// [`crate::script_commands::transform_or_parent_overlay_is_empty`]); and this
/// returns `None` when the walk finds no dirty ancestor and `entity` itself is
/// clean, so an untouched entity in a frame that wrote elsewhere still reads its
/// live global directly.
///
/// Robustness: the walk is bounded by [`MAX_ANCESTOR_WALK`] and a visited check,
/// so a transient overlay-induced cycle or dangling parent stops the overlay
/// recompute instead of hanging. The walk ends at a parent with no 3D
/// transform, as propagation does. A missing live `GlobalTransform3D` on `entity`
/// preserves the caller's `ComponentNotFound` semantics; a missing global on the
/// base ancestor's parent uses identity, matching propagation's missing-parent
/// guard.
///
/// Returns `None` when not in deferred mode, when neither `entity` nor any
/// ancestor is overlay-dirty, or when `entity` has no live `GlobalTransform3D`.
pub(super) fn overlaid_global_transform_3d(
    world: &World,
    entity: Entity,
) -> Option<GlobalTransform3D> {
    if !crate::script_commands::is_deferred() {
        return None;
    }
    // Hot path: a frame with no pending transform/parent writes anywhere cannot
    // have a dirty ancestor, so skip the walk and let the caller read the live
    // global. Two cheap thread-local emptiness checks.
    if crate::script_commands::transform_or_parent_overlay_is_empty() {
        return None;
    }
    // The read-through only overlays a *live* component; if the entity has no
    // GlobalTransform3D the caller reports ComponentNotFound, unchanged.
    let _ = world.get_component::<GlobalTransform3D>(entity)?;

    // Walk up the (overlay-aware) ancestor chain, recording it top-to-bottom is
    // easier as bottom-to-top then reverse. Track the index of the HIGHEST
    // overlay-dirty entity; everything strictly above it has a valid live
    // global. A visited set + depth cap bound transient cycles/dangling parents.
    let mut chain: Vec<Entity> = Vec::new();
    let mut visited: std::collections::HashSet<Entity> = std::collections::HashSet::new();
    let mut highest_dirty: Option<usize> = None;

    let mut cursor = Some(entity);
    while let Some(e) = cursor {
        if chain.len() >= MAX_ANCESTOR_WALK || !visited.insert(e) {
            // Cycle or pathological depth: stop the overlay recompute.
            return None;
        }
        if entity_is_overlay_dirty(e) {
            highest_dirty = Some(chain.len());
        }
        chain.push(e);
        cursor = overlaid_parent(world, e);
    }

    // No dirty entity anywhere on the chain (including `entity` itself): the live
    // global is already correct, so let the caller read it directly.
    let highest_dirty = highest_dirty?;

    // `chain` is bottom (`entity`, index 0) to top (root, last). The base is the
    // live global of the highest-dirty ancestor's PARENT; everything from that
    // parent upward is clean this frame, so its live global is authoritative.
    // Identity when the highest-dirty entity is itself a root.
    let base = match overlaid_parent(world, chain[highest_dirty]) {
        Some(p) => world
            .get_component::<GlobalTransform3D>(p)
            .map(|value| *value)
            .unwrap_or_else(GlobalTransform3D::identity),
        None => GlobalTransform3D::identity(),
    };

    // Recombine downward from the highest-dirty ancestor to `entity` (index 0),
    // overlaying each entity's local — exactly the order and math propagation
    // applies, so the same-frame read matches the next-frame propagated value.
    let mut global = base;
    for &e in chain[..=highest_dirty].iter().rev() {
        global = global.combined_with_local(&overlaid_local(world, e));
    }
    Some(global)
}
