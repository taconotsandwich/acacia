//! World-wide node queries: the root nodes, a search by name or tags, and an
//! absolute [`NodePath`].
//!
//! Every query reads the engine's `Name`, `Parent`, `Children` and `Tags`
//! components through the same name seam as any other component, so none of
//! them touches `ComponentTypeId::of`. A node here is what the rest of the
//! script hierarchy treats as one: a live entity with a `Name`. Roots are the
//! nodes without a `Parent`, lowest entity index first.

use alloc::vec::Vec;

use acacia_core::ComponentTypeId;
use acacia_ecs::{ActivityPolicy, Children, Entity, Name, Parent, TagQuery, TagRegistry, Tags, WorldAccess};

use super::ScriptCtx;
use super::hierarchy::find_direct_child;
use crate::access::read_component;
use crate::reference::NodePath;

/// The world's node graph as a script reaches it, beyond its own node.
pub struct World;

impl World {
    /// The live root nodes, lowest entity index first.
    ///
    /// A declared-access script must declare `read(Name)` and, when `Parent`
    /// is registered, `read(Parent)`.
    pub fn roots(ctx: &ScriptCtx<'_>) -> Vec<Entity> {
        let Some((cell, name_id, parent_id)) = root_scan(ctx) else {
            return Vec::new();
        };
        let mut roots: Vec<Entity> = root_nodes(cell, name_id, parent_id).collect();
        roots.sort_unstable_by_key(|entity| entity.index());
        roots
    }

    /// The first live node named `name` (exact, case-sensitive), or `None`.
    ///
    /// Matches the engine's `acacia_node_find_by_name`: a flat scan with no
    /// path form. [`ActivityPolicy::Active`] skips a node inactive in the
    /// hierarchy, so a disabled node and everything under it is not found;
    /// [`ActivityPolicy::IncludeInactive`] searches every live node.
    ///
    /// A declared-access script must declare `read(Name)`; the runner's
    /// structural reads already freeze the archetype set and liveness for the
    /// scan. The smallest-index match wins, and each row is read through a
    /// borrow taken and dropped inside the comparison.
    pub fn find_by_name(ctx: &ScriptCtx<'_>, name: &str, activity: ActivityPolicy) -> Option<Entity> {
        let (cell, name_id) = node_scan(ctx)?;
        nodes(cell, name_id, activity)
            .filter(|&node| read_component::<Name>(cell, node, name_id).is_some_and(|value| value.0 == name))
            .min_by_key(|entity| entity.index())
    }

    /// Resolve an absolute [`NodePath`] from the root nodes: the first segment
    /// names a root (lowest entity index first) and each further segment a
    /// direct child by exact `Name`. `None` for [`NodePath::THIS`], which is
    /// relative.
    ///
    /// A declared-access script must declare `read(Name)`, `read(Parent)`
    /// (when `Parent` is registered), and `read(Children)` for multi-segment
    /// paths.
    pub fn get_node(ctx: &ScriptCtx<'_>, path: &NodePath) -> Option<Entity> {
        if path.is_self() {
            return None;
        }
        let (cell, name_id, parent_id) = root_scan(ctx)?;
        let mut segments = path.value().split('/');
        let first = segments.next()?;
        let mut current = root_nodes(cell, name_id, parent_id)
            .filter(|&node| read_component::<Name>(cell, node, name_id).is_some_and(|value| value.0 == first))
            .min_by_key(|entity| entity.index())?;
        let mut segments = segments.peekable();
        if segments.peek().is_some() {
            let children_id = ctx.resolve::<Children>()?;
            if let Some(view) = ctx.declared_view() {
                view.require_readable(children_id, "Children");
            }
            for segment in segments {
                current = find_direct_child(cell, current, segment, children_id, name_id)?;
            }
        }
        Some(current)
    }

    /// Every live node whose tags satisfy `query`, lowest entity index first.
    /// A node with no `Tags` component is matched as carrying no tags.
    ///
    /// [`ActivityPolicy::Active`] skips nodes inactive in the hierarchy. Empty
    /// when the world has no [`TagRegistry`] or the host has not exposed it.
    ///
    /// A declared-access script must declare `read(Name)`, `read(Tags)` (when
    /// `Tags` is registered) and `resource_read(TagRegistry)`.
    pub fn find_tags(ctx: &ScriptCtx<'_>, query: &TagQuery, activity: ActivityPolicy) -> Vec<Entity> {
        let Some((cell, name_id)) = node_scan(ctx) else {
            return Vec::new();
        };
        let tags_id = ctx.resolve::<Tags>();
        if let (Some(view), Some(tags_id)) = (ctx.declared_view(), tags_id) {
            view.require_readable(tags_id, "Tags");
        }
        let Some(registry) = ctx.resource::<TagRegistry>() else {
            return Vec::new();
        };
        let untagged = Tags::default();
        let mut found: Vec<Entity> = nodes(cell, name_id, activity)
            .filter(|&node| {
                let tags = tags_id.and_then(|id| read_component::<Tags>(cell, node, id));
                query.matches(tags.as_deref().unwrap_or(&untagged), &registry)
            })
            .collect();
        found.sort_unstable_by_key(|entity| entity.index());
        found
    }
}

/// Resolve and gate `Name` for a world-wide node scan, releasing any parked
/// component row first so the scan's own borrows cannot overlap it.
fn node_scan<'w>(ctx: &ScriptCtx<'w>) -> Option<(WorldAccess<'w>, ComponentTypeId)> {
    let name_id = ctx.resolve::<Name>()?;
    if let Some(view) = ctx.declared_view() {
        view.require_readable(name_id, "Name");
    }
    ctx.release_component_borrow();
    Some((ctx.world_access(), name_id))
}

/// [`node_scan`], plus `Parent` resolved and gated for telling roots apart.
fn root_scan<'w>(ctx: &ScriptCtx<'w>) -> Option<(WorldAccess<'w>, ComponentTypeId, Option<ComponentTypeId>)> {
    let (cell, name_id) = node_scan(ctx)?;
    let parent_id = ctx.resolve::<Parent>();
    if let (Some(view), Some(parent_id)) = (ctx.declared_view(), parent_id) {
        view.require_readable(parent_id, "Parent");
    }
    Some((cell, name_id, parent_id))
}

/// Every live node, in archetype order, optionally skipping the ones inactive
/// in the hierarchy.
fn nodes(cell: WorldAccess<'_>, name_id: ComponentTypeId, activity: ActivityPolicy) -> impl Iterator<Item = Entity> {
    let active_only = activity == ActivityPolicy::Active;
    cell.archetypes()
        .tables()
        .filter(move |table| table.has_component(name_id))
        .flat_map(|table| table.rows().map(|(_, entity)| entity))
        .filter(move |&node| !active_only || cell.is_active_in_hierarchy(node))
}

/// Every live node without a `Parent`, in archetype order.
fn root_nodes(
    cell: WorldAccess<'_>,
    name_id: ComponentTypeId,
    parent_id: Option<ComponentTypeId>,
) -> impl Iterator<Item = Entity> {
    cell.archetypes()
        .tables()
        .filter(move |table| table.has_component(name_id) && parent_id.is_none_or(|pid| !table.has_component(pid)))
        .flat_map(|table| table.rows().map(|(_, entity)| entity))
}
