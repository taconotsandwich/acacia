use std::sync::atomic::{AtomicU32, Ordering};

use crate::resource::VirtualResourceId;

static NEXT_GRAPH_ID: AtomicU32 = AtomicU32::new(1);

pub(crate) fn next_graph_id() -> u32 {
    loop {
        let id = NEXT_GRAPH_ID.fetch_add(1, Ordering::Relaxed);
        if id != 0 {
            return id;
        }
    }
}

/// Typed handle to a texture declared or imported in a [`crate::RenderGraph`].
///
/// Handles are scoped to the graph instance that produced them; passing a handle
/// from an earlier frame or another graph returns [`crate::RenderGraphError::InvalidHandle`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct RenderTextureHandle {
    pub(crate) graph_id: u32,
    pub(crate) resource_id: u32,
}

impl RenderTextureHandle {
    /// Sentinel invalid texture handle.
    pub const INVALID: Self = Self {
        graph_id: 0,
        resource_id: 0,
    };

    pub(crate) const fn new(graph_id: u32, resource_id: VirtualResourceId) -> Self {
        Self {
            graph_id,
            resource_id: resource_id.0,
        }
    }

    /// Whether this handle references a non-null graph resource slot.
    pub const fn is_valid(self) -> bool {
        self.graph_id != 0
    }

    pub(crate) const fn to_raw(self) -> u64 {
        ((self.graph_id as u64) << 32) | (self.resource_id as u64)
    }

    pub(crate) const fn from_raw(raw: u64) -> Self {
        Self {
            graph_id: (raw >> 32) as u32,
            resource_id: raw as u32,
        }
    }

    pub(crate) const fn virtual_id(self) -> VirtualResourceId {
        VirtualResourceId(self.resource_id)
    }
}

/// Typed handle to a buffer declared or imported in a [`crate::RenderGraph`].
///
/// Handles are scoped to the graph instance that produced them; passing a handle
/// from an earlier frame or another graph returns [`crate::RenderGraphError::InvalidHandle`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct RenderBufferHandle {
    pub(crate) graph_id: u32,
    pub(crate) resource_id: u32,
}

impl RenderBufferHandle {
    /// Sentinel invalid buffer handle.
    pub const INVALID: Self = Self {
        graph_id: 0,
        resource_id: 0,
    };

    pub(crate) const fn new(graph_id: u32, resource_id: VirtualResourceId) -> Self {
        Self {
            graph_id,
            resource_id: resource_id.0,
        }
    }

    /// Whether this handle references a non-null graph resource slot.
    pub const fn is_valid(self) -> bool {
        self.graph_id != 0
    }

    pub(crate) const fn to_raw(self) -> u64 {
        ((self.graph_id as u64) << 32) | (self.resource_id as u64)
    }

    pub(crate) const fn from_raw(raw: u64) -> Self {
        Self {
            graph_id: (raw >> 32) as u32,
            resource_id: raw as u32,
        }
    }

    pub(crate) const fn virtual_id(self) -> VirtualResourceId {
        VirtualResourceId(self.resource_id)
    }
}
