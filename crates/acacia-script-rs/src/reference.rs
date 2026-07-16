//! Authored reference fields for Rust scripts.
//!
//! Two `#[field]` types let a script hold a reference the editor resolves at
//! authoring time and the runtime resolves at play time:
//!
//! - [`NodeRef`] - a reference to another node in the same world. Authored as
//!   the target node's UUID (the same id the node file assigns), stored inline
//!   in the script's field table as a string. At play time
//!   [`ScriptCtx::resolve_node`](crate::ScriptCtx::resolve_node) turns the stored
//!   UUID into the live [`Entity`](acacia_ecs::Entity) via the world's id->entity
//!   map.
//! - `acacia_core::AssetRef<T>` - a reference to a project asset. The asset
//!   *handle is* the asset id, so no runtime resolution step is needed: the
//!   deserialized `AssetRef` is already the usable handle. Its
//!   [`FieldValue`](crate::__private::FieldValue) impl lives in
//!   [`crate::fields`] alongside the scalar impls.
//!
//! Both are authored as an inline UUID string, so they ride the exact same
//! language-agnostic TOML field-payload path as a `String` field: no bespoke
//! reference machinery crosses the ABI, and the editor writes them with its
//! existing node / asset pickers.

use uuid::Uuid;

/// A reference to another node, authored as that node's UUID.
///
/// A `NodeRef` stores only the authored target id; it is deliberately *not* an
/// [`Entity`](acacia_ecs::Entity), because entity handles are per-play-session
/// and a `NodeRef` must round-trip through the authored node file. The default
/// (`NodeRef::UNSET`) is the nil UUID, meaning "no target". Resolve it to the
/// live entity inside a callback with
/// [`ScriptCtx::resolve_node`](crate::ScriptCtx::resolve_node), which consults the
/// world's authored-id -> entity map (populated as the node file loads).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct NodeRef {
    /// The authored target node UUID; nil when unset.
    id: Uuid,
}

impl NodeRef {
    /// The unset reference (the nil UUID; no target).
    pub const UNSET: NodeRef = NodeRef { id: Uuid::nil() };

    /// A reference to the node with the given authored `uuid`.
    pub fn from_uuid(uuid: Uuid) -> NodeRef {
        NodeRef { id: uuid }
    }

    /// The authored target UUID (nil when [unset](NodeRef::is_unset)).
    pub fn uuid(&self) -> Uuid {
        self.id
    }

    /// Whether this reference has no target (the nil UUID).
    pub fn is_unset(&self) -> bool {
        self.id.is_nil()
    }
}

impl Default for NodeRef {
    fn default() -> NodeRef {
        NodeRef::UNSET
    }
}
