//! Hierarchy queries and node liveness.
//!
//! [`parent`](super::ScriptCtx::parent) and
//! [`children`](super::ScriptCtx::children) read the engine's `Parent` /
//! `Children` components through the same name seam as any other component, so
//! they never touch `ComponentTypeId::of`. [`find_node`](super::ScriptCtx::find_node)
//! mirrors the engine's `acacia_node_find_by_name`: a flat, exact,
//! case-sensitive first match over `Name`-bearing entities. The engine has no
//! hierarchical *path* lookup, so "path-or-name" reduces to a name.

use acacia_ecs::{Children, Entity, Name, Parent, WorldAccess};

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
    ///
    /// Available to declared-access scripts with no extra declaration: the
    /// authored-id map is mutated only by structural writers, and the runner
    /// already widens every declared node with `world_structural_allocation_read`,
    /// which the scheduler serializes against every such writer - so reading the
    /// map through the cell during a parallel window is sound.
    pub fn resolve_node(&self, node_ref: NodeRef) -> Option<Entity> {
        if node_ref.is_unset() {
            return None;
        }
        match self.declared_view() {
            None => {
                // SAFETY: exclusive callback dispatch freezes structural maps.
                unsafe {
                    WorldAccess::with_raw(self.world_ptr(), |world| {
                        world.lookup_by_id(node_ref.uuid())
                    })
                }
            }
            // SAFETY: the authored-id map is frozen for this parallel window under
            // the node's widened `world_structural_allocation_read`; the cell
            // wraps the live world and forms no `&World`.
            Some(view) => unsafe {
                WorldAccess::with_raw(view.world, |world| world.lookup_by_id(node_ref.uuid()))
            },
        }
    }

    /// The parent of `node`, or `None` if it is a root (or dead).
    ///
    /// Reads through the `Parent` column, so a declared-access script must declare
    /// `read(Parent)` (else the designed violation names `Parent`).
    pub fn parent(&self, node: Entity) -> Option<Entity> {
        self.get_on::<Parent>(node).map(|parent| parent.0)
    }

    /// The direct children of `node`, in order; empty if it has none (or is
    /// dead).
    ///
    /// Reads through the `Children` column, so a declared-access script must
    /// declare `read(Children)` (else the designed violation names `Children`).
    pub fn children(&self, node: Entity) -> Vec<Entity> {
        self.get_on::<Children>(node)
            .map(|children| children.0.to_vec())
            .unwrap_or_default()
    }

    /// The first live entity named `name` (exact, case-sensitive), or `None`.
    ///
    /// Matches the engine's `find_by_name` semantics; there is no path form.
    ///
    /// Available to declared-access scripts that declare `read(Name)`: the scan is
    /// world-global, but it is expressible as declared access - `read(Name)` plus
    /// the runner's already-widened structural / allocator reads (which freeze the
    /// archetype set and serialize liveness). The declared arm scans the
    /// `Name`-bearing tables through the gated cell and takes the smallest-index
    /// match, reproducing the exclusive `all_entities` order exactly; without
    /// `read(Name)` it raises the designed violation naming `Name`.
    pub fn find_node(&self, name: &str) -> Option<Entity> {
        let id = self.resolve::<Name>()?;
        match self.declared_view() {
            None => unsafe {
                WorldAccess::with_raw(self.world_ptr(), |world| {
                    world
                        .archetypes()
                        .tables_iter()
                        .filter(|table| table.has_component(id))
                        .flat_map(|table| {
                            table
                                .entities()
                                .iter()
                                .enumerate()
                                .filter_map(|(row, entity)| {
                                    let ptr = table.column_raw_parts(id)?.0;
                                    let value = &*ptr.cast::<Name>().add(row);
                                    (value.0 == name).then_some(*entity)
                                })
                        })
                        .min_by_key(|entity| entity.index())
                })
            },
            // SAFETY: the view points to the live world and `id` is the host `Name`
            // column; `find_named` gates `read(Name)` before touching it.
            Some(view) => unsafe { view.find_named(id, name) },
        }
    }

    /// Whether `node` refers to a currently-live entity.
    pub fn is_alive(&self, node: Entity) -> bool {
        self.node_is_alive(node)
    }
}
