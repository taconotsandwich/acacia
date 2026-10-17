use acacia_core::Entity;
use acacia_ecs::transform2d::{GlobalTransform2D, LocalTransform2D};
use acacia_ecs::world::World;

/// Upper bound on the 2D ancestor walk. The chain is normally a handful of
/// nodes; this only exists so a transient overlay-induced cycle or a
/// pathologically deep hierarchy stops the overlay recompute instead of looping
/// forever. Matches the 3D read-through's cap.
const MAX_ANCESTOR_WALK: usize = 4096;

/// Resolve `entity`'s 2D transform parent for the same-frame read-through: a
/// pending reparent (parent overlay) wins over the live `Parent` component.
/// Mirrors `acacia_entity_get_parent`'s precedence so the walk follows the
/// hierarchy the frame's writes are building. The 2D hierarchy shares the
/// `Parent`/`Children` components with 3D, so this resolution is identical to
/// the 3D side. A parent with no 2D transform, live or pending (a general
/// node), is no transform parent: propagation makes its child a root.
#[inline]
fn overlaid_parent_2d(world: &World, entity: Entity) -> Option<Entity> {
    crate::script_commands::overlay_get_parent(entity)
        .unwrap_or_else(|| {
            world
                .get_component::<acacia_ecs::hierarchy::Parent>(entity)
                .map(|p| p.0)
        })
        .filter(|&parent| {
            world.get_component::<LocalTransform2D>(parent).is_some()
                || world.get_component::<GlobalTransform2D>(parent).is_some()
                || crate::script_commands::overlay_get_2d(parent).is_some()
        })
}

/// `true` when `entity` carries any pending 2D transform or parent overlay this
/// frame — i.e. a same-frame script write that 2D propagation has not yet
/// applied. (A pending 3D transform overlay cannot affect a 2D descendant; see
/// [`crate::script_commands::transform_2d_or_parent_overlay_is_empty`].)
#[inline]
fn entity_is_overlay_dirty_2d(entity: Entity) -> bool {
    crate::script_commands::overlay_get_2d(entity).is_some()
        || crate::script_commands::overlay_get_parent(entity).is_some()
}

/// The overlaid local 2D transform of `entity`: overlay fields merged over the
/// live `LocalTransform2D` (or identity if the entity somehow lacks a live
/// local).
#[inline]
fn overlaid_local_2d(world: &World, entity: Entity) -> LocalTransform2D {
    let mut local = world
        .get_component::<LocalTransform2D>(entity)
        .map(|value| *value)
        .unwrap_or_else(LocalTransform2D::identity);
    if let Some(pending) = crate::script_commands::overlay_get_2d(entity) {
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

/// Read-through world transform for the 2D global-space getters. The 2D analog
/// of `overlaid_global_transform_3d`.
///
/// During deferred dispatch a script's writes are recorded in the 2D transform
/// overlay (see [`acacia_entity_set_position_2d`] /
/// [`acacia_entity_set_transform_2d`]) and the parent overlay (pending
/// reparents). The world-space getters (`GlobalTransform2D`) are otherwise only
/// refreshed by 2D transform propagation, which runs in a later phase, so
/// without this they would return the start-of-phase (stale) world value within
/// the same frame.
///
/// This recomputes `entity`'s world transform so it reflects every same-frame
/// overlay write on `entity` AND on every ancestor of `entity` — transform
/// field writes and pending reparents alike — exactly as propagation will at
/// flush:
///
/// 1. Walk up from `entity` using overlay-parent-then-live-parent at each step
///    (a pending reparent changes the chain itself), recording the chain.
/// 2. Find the HIGHEST ancestor in the chain carrying any pending 2D transform
///    or parent overlay. Above it, the live `GlobalTransform2D` is valid.
/// 3. Take that ancestor's parent's live global as the base (identity for a
///    root), then recombine downward through each chain entity's overlaid local
///    via [`GlobalTransform2D::combined_with_local`] — the same affine
///    composition, in the same order, that propagation uses. Same-frame reads
///    therefore agree with the post-flush propagated globals (exact bar f32
///    decomposition noise; see the flush-equivalence golden test).
///
/// Fast paths: the getters skip this entirely when the overlay holds no pending
/// 2D transform/parent writes at all (see
/// [`crate::script_commands::transform_2d_or_parent_overlay_is_empty`]); and
/// this returns `None` when the walk finds no dirty ancestor and `entity` itself
/// is clean, so an untouched entity in a frame that wrote elsewhere still reads
/// its live global directly.
///
/// Robustness: the walk is bounded by [`MAX_ANCESTOR_WALK`] and a visited check,
/// so a transient overlay-induced cycle or dangling parent stops the overlay
/// recompute instead of hanging. The walk ends at a parent with no 2D
/// transform, as propagation does. A missing live `GlobalTransform2D` on `entity`
/// preserves the caller's `ComponentNotFound` semantics; a missing global on the
/// base ancestor's parent uses identity, matching propagation's missing-parent
/// guard.
///
/// Returns `None` when not in deferred mode, when neither `entity` nor any
/// ancestor is overlay-dirty, or when `entity` has no live `GlobalTransform2D`.
pub(super) fn overlaid_global_transform_2d(
    world: &World,
    entity: Entity,
) -> Option<GlobalTransform2D> {
    if !crate::script_commands::is_deferred() {
        return None;
    }
    // Hot path: a frame with no pending 2D transform/parent writes anywhere
    // cannot have a dirty ancestor, so skip the walk and let the caller read the
    // live global. Two cheap thread-local emptiness checks.
    if crate::script_commands::transform_2d_or_parent_overlay_is_empty() {
        return None;
    }
    // The read-through only overlays a *live* component; if the entity has no
    // GlobalTransform2D the caller reports ComponentNotFound, unchanged.
    let _ = world.get_component::<GlobalTransform2D>(entity)?;

    // Walk up the (overlay-aware) ancestor chain, recording it bottom-to-top.
    // Track the index of the HIGHEST overlay-dirty entity; everything strictly
    // above it has a valid live global. A visited set + depth cap bound
    // transient cycles/dangling parents.
    let mut chain: Vec<Entity> = Vec::new();
    let mut visited: std::collections::HashSet<Entity> = std::collections::HashSet::new();
    let mut highest_dirty: Option<usize> = None;

    let mut cursor = Some(entity);
    while let Some(e) = cursor {
        if chain.len() >= MAX_ANCESTOR_WALK || !visited.insert(e) {
            // Cycle or pathological depth: stop the overlay recompute.
            return None;
        }
        if entity_is_overlay_dirty_2d(e) {
            highest_dirty = Some(chain.len());
        }
        chain.push(e);
        cursor = overlaid_parent_2d(world, e);
    }

    // No dirty entity anywhere on the chain (including `entity` itself): the live
    // global is already correct, so let the caller read it directly.
    let highest_dirty = highest_dirty?;

    // `chain` is bottom (`entity`, index 0) to top (root, last). The base is the
    // live global of the highest-dirty ancestor's PARENT; everything from that
    // parent upward is clean this frame, so its live global is authoritative.
    // Identity when the highest-dirty entity is itself a root.
    let base = match overlaid_parent_2d(world, chain[highest_dirty]) {
        Some(p) => world
            .get_component::<GlobalTransform2D>(p)
            .map(|value| *value)
            .unwrap_or_else(GlobalTransform2D::identity),
        None => GlobalTransform2D::identity(),
    };

    // Recombine downward from the highest-dirty ancestor to `entity` (index 0),
    // overlaying each entity's local — exactly the order and math propagation
    // applies, so the same-frame read matches the next-frame propagated value.
    let mut global = base;
    for &e in chain[..=highest_dirty].iter().rev() {
        global = global.combined_with_local(&overlaid_local_2d(world, e));
    }
    Some(global)
}
