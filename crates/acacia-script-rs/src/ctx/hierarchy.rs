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
use crate::reference::NodeRef;

impl ScriptCtx {
    /// Resolve an authored [`NodeRef`] to its live [`Entity`], or `None` when the
    /// reference is [unset](NodeRef::is_unset) or its target node is not present
    /// in the world (never loaded, or already destroyed).
    ///
    /// A `NodeRef` stores the target node's authored UUID; the world assigns each
    /// loaded node that same UUID (`assign_specific_id`), so this is a direct
    /// lookup through the world's authored-id -> entity map. It is the runtime
    /// half of the reference field: the editor writes the target's UUID at author
    /// time, and a callback turns it back into an entity here.
    pub fn resolve_node(&self, node_ref: NodeRef) -> Option<Entity> {
        if node_ref.is_unset() {
            return None;
        }
        self.whole_world_ref("resolve_node")
            .lookup_by_id(node_ref.uuid())
    }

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
    /// This scans every entity, which is world-global state a declared-access
    /// script cannot soundly reach, so it panics crudely there.
    pub fn find_node(&self, name: &str) -> Option<Entity> {
        let id = self.resolve::<Name>()?;
        let world = self.whole_world_ref("find_node");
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
        self.node_is_alive(node)
    }
}
