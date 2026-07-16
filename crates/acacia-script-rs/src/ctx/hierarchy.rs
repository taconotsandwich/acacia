//! Hierarchy queries and node liveness.
//!
//! [`parent`](super::ScriptCtx::parent) and
//! [`children`](super::ScriptCtx::children) read the engine's `Parent` /
//! `Children` components through the same name seam as any other component, so
//! they never touch `ComponentTypeId::of`. [`find_node`](super::ScriptCtx::find_node)
//! mirrors the engine's `acacia_node_find_by_name`: a flat, exact,
//! case-sensitive first match over `Name`-bearing entities. The engine has no
//! hierarchical *path* lookup, so "path-or-name" reduces to a name.

use acacia_ecs::{Children, Entity, Name, Parent};

use super::ScriptCtx;

impl ScriptCtx {
    /// The parent of `node`, or `None` if it is a root (or dead).
    pub fn parent(&self, node: Entity) -> Option<Entity> {
        self.get_on::<Parent>(node).map(|parent| parent.0)
    }

    /// The direct children of `node`, in order; empty if it has none (or is
    /// dead).
    pub fn children(&self, node: Entity) -> Vec<Entity> {
        self.get_on::<Children>(node)
            .map(|children| children.0.to_vec())
            .unwrap_or_default()
    }

    /// The first live entity named `name` (exact, case-sensitive), or `None`.
    ///
    /// Matches the engine's `find_by_name` semantics; there is no path form.
    pub fn find_node(&self, name: &str) -> Option<Entity> {
        let id = self.resolve::<Name>()?;
        let world = self.world_ref();
        world.all_entities().find(|&entity| {
            world
                .get_component_ptr_by_id(entity, id)
                // SAFETY: `id` is the `Name` column (module seam); `ptr`
                // addresses a live `Name` element for `entity`, valid while the
                // shared world borrow is held.
                .is_some_and(|ptr| unsafe { (*ptr.cast::<Name>()).0.as_str() == name })
        })
    }

    /// Whether `node` refers to a currently-live entity.
    pub fn is_alive(&self, node: Entity) -> bool {
        self.world_ref().is_alive(node)
    }
}
