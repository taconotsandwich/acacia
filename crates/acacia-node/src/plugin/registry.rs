use alloc::string::String;
use alloc::vec::Vec;

use acacia_core::__private::collections::HashMap;

use acacia_core::Entity;
use acacia_ecs::Resource;
use uuid::Uuid;

use crate::operation::NodeLoadOperation;

/// Runtime-only marker for entities that are valid user-facing Nodes.
/// Not serialized -- raw ECS entities intentionally lack this component.
#[derive(Debug, Clone, Copy, PartialEq, Eq, acacia_ecs::Component)]
pub struct NodeMarker;

/// The dimension kind of a node, fixed at creation.
///
/// - `General` carries no transform component of any kind: a purely logical
///   node (script host, manager, group anchor).
/// - `D2` carries `Transform2D`/`WorldTransform2D`.
/// - `D3` carries `Transform3D`/`WorldTransform3D`.
///
/// Stored as an explicit marker component, stamped at every creation and load
/// site. Dimension is authoritative and is *never* inferred from
/// transform-component presence at runtime: presence inference cannot
/// distinguish a general node from a half-constructed or corrupted dimensional
/// node, and a single stray transform write would silently change the answer.
/// The `repr(u8)` layout matches the FFI dimension code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, acacia_ecs::Component)]
#[repr(u8)]
pub enum NodeDimension {
    General = 0,
    D2 = 1,
    D3 = 2,
}

impl NodeDimension {
    /// The FFI/wire code for this dimension. Mirrors `repr(u8)`.
    #[doc(hidden)]
    pub fn as_u8(self) -> u8 {
        self as u8
    }

    /// Parse a dimension from its FFI/wire code, or `None` if out of range.
    #[doc(hidden)]
    pub fn from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(NodeDimension::General),
            1 => Some(NodeDimension::D2),
            2 => Some(NodeDimension::D3),
            _ => None,
        }
    }

    /// The lowercase serialized dimension key for this kind: `"general"`,
    /// `"2d"`, or `"3d"`. The inverse of [`NodeDimension::from_serialized_key`].
    #[doc(hidden)]
    pub fn as_serialized_key(self) -> &'static str {
        match self {
            NodeDimension::General => "general",
            NodeDimension::D2 => "2d",
            NodeDimension::D3 => "3d",
        }
    }

    /// Parse a dimension from its serialized key (`"general"`/`"2d"`/`"3d"`,
    /// lowercase), or `None` for any other string. The inverse of
    /// [`NodeDimension::as_serialized_key`].
    #[doc(hidden)]
    pub fn from_serialized_key(key: &str) -> Option<Self> {
        match key {
            "general" => Some(NodeDimension::General),
            "2d" => Some(NodeDimension::D2),
            "3d" => Some(NodeDimension::D3),
            _ => None,
        }
    }
}

/// Runtime-only component that tags an entity with the loaded node it belongs to.
/// Not serialized -- purely a runtime ownership marker.
///
/// Ownership follows the hierarchy: `World::set_parent` gives the moved node
/// and its whole subtree the new parent's owner, or takes theirs away when the
/// parent has none, as moving a node under another scene's node moves it into
/// that scene. A node moved to the root keeps its owner.
///
/// Unloading the file despawns every entity it owns together with its whole
/// subtree, as destroying a parent destroys its children, whatever owner a
/// descendant carries. An entity survives the unload only when neither it nor
/// an ancestor belongs to the file.
///
/// A file whose roots all die, with an unload of another file or with any
/// destroyed parent, or move under a parent outside the file, is unloaded
/// too: each run of the loaded-node system drops from
/// [`LoadedNode::root_entities`] every root that is dead or no longer the
/// file's, and unloads a file left with none.
///
/// A clone copies it: a copy of a loaded node belongs to the same file and
/// goes when the file unloads, unless the clone is placed under a parent, whose
/// owner it takes. A copy is never a loaded root, since
/// [`LoadedNode::root_entities`] lists only the entities the load spawned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, acacia_ecs::Component)]
pub struct LoadedNodeOwner(pub Uuid);

/// Metadata for a loaded node.
#[derive(Debug, Clone)]
pub struct LoadedNode {
    pub node_id: Uuid,
    pub name: String,
    /// The file the load read, or empty for a world handed over in memory.
    pub path: String,
    /// The roots the load spawned. Each run of the loaded-node system drops
    /// the ones that died or no longer belong to the file.
    pub root_entities: Vec<Entity>,
}

/// Resource that tracks loaded nodes, active async operations, and pending unloads.
pub struct LoadedNodeRegistry {
    pub(super) loaded_nodes: HashMap<Uuid, LoadedNode>,
    pub(super) operations: Vec<NodeLoadOperation>,
    pub(super) pending_unloads: Vec<Uuid>,
}

impl Resource for LoadedNodeRegistry {}

impl LoadedNodeRegistry {
    pub fn new() -> Self {
        LoadedNodeRegistry {
            loaded_nodes: HashMap::new(),
            operations: Vec::new(),
            pending_unloads: Vec::new(),
        }
    }

    /// Queue a new node load operation for tracking.
    pub fn push_operation(&mut self, op: NodeLoadOperation) {
        self.operations.push(op);
    }

    /// Get all active operations.
    pub fn operations(&self) -> &[NodeLoadOperation] {
        &self.operations
    }

    /// Get all loaded nodes.
    pub fn loaded_nodes(&self) -> &HashMap<Uuid, LoadedNode> {
        &self.loaded_nodes
    }

    /// Get a specific loaded node by ID.
    pub fn get_node(&self, id: Uuid) -> Option<&LoadedNode> {
        self.loaded_nodes.get(&id)
    }

    /// Check if a node is currently loaded.
    pub fn is_loaded(&self, id: Uuid) -> bool {
        self.loaded_nodes.contains_key(&id)
    }

    /// Check if a node unload has already been requested.
    pub fn is_unload_pending(&self, id: Uuid) -> bool {
        self.pending_unloads.contains(&id)
    }

    /// Register a newly loaded node.
    pub fn register_node(&mut self, node: LoadedNode) {
        self.loaded_nodes.insert(node.node_id, node);
    }

    /// Remove a node's metadata. Returns the removed node if found.
    pub fn remove_node(&mut self, id: Uuid) -> Option<LoadedNode> {
        self.loaded_nodes.remove(&id)
    }

    /// Request unloading a node by ID. Processed at end of frame.
    pub fn request_unload(&mut self, node_id: Uuid) -> bool {
        if !self.loaded_nodes.contains_key(&node_id) || self.is_unload_pending(node_id) {
            return false;
        }

        self.pending_unloads.push(node_id);
        true
    }
}

impl Default for LoadedNodeRegistry {
    fn default() -> Self {
        Self::new()
    }
}
