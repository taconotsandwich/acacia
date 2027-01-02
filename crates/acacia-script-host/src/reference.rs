//! Authored reference fields for Rust scripts.
//!
//! Two `#[field]` types let a script hold a reference the editor resolves at
//! authoring time and the runtime resolves at play time:
//!
//! - [`NodeId`] - a reference to another node in the same world. Authored as
//!   the target node's UUID (the same id the node file assigns), stored inline
//!   in the script's field table as a string. At play time
//!   [`ScriptCtx::resolve_node`](crate::ctx::ScriptCtx::resolve_node) turns the stored
//!   UUID into the live [`Entity`](acacia_ecs::Entity) via the world's id->entity
//!   map.
//! - `acacia_core::AssetRef<T>` - a reference to a project asset. The asset
//!   *handle is* the asset id, so no runtime resolution step is needed: the
//!   deserialized `AssetRef` is already the usable handle. Its
//!   [`FieldValue`](crate::export::FieldValue) impl lives in
//!   [`crate::fields`] alongside the scalar impls.
//!
//! Both are authored as an inline UUID string, so they ride the exact same
//! language-agnostic TOML field-payload path as a `String` field: no bespoke
//! reference machinery crosses the ABI, and the editor writes them with its
//! existing node / asset pickers.

use alloc::borrow::Cow;
use alloc::string::String;
use core::fmt;
use core::str::FromStr;
use uuid::Uuid;

/// Why a candidate [`NodeId`] string is invalid.
#[derive(Clone, Copy, PartialEq, Eq, Debug, thiserror::Error)]
pub enum NodeIdParseError {
    /// The input was empty or whitespace-only.
    #[error("node id must not be empty")]
    Empty,
    /// The input was the nil UUID (`00000000-0000-0000-0000-000000000000`).
    #[error("node id must not be the nil UUID")]
    NilUuid,
    /// The input was not a valid UUID.
    #[error("invalid node id UUID")]
    InvalidUuid,
}

/// A node's stable identity: the UUID its node file assigns, the twin of the
/// managed `NodeId`.
///
/// A `NodeId` is deliberately *not* an [`Entity`](acacia_ecs::Entity), because
/// entity handles are per-play-session and a `NodeId` must round-trip through
/// the authored node file; a script field holding one references that node.
/// The default ([`NodeId::NIL`]) is the nil UUID, meaning "no node". Resolve it
/// to the live entity inside a callback with
/// [`ScriptCtx::resolve_node`](crate::ctx::ScriptCtx::resolve_node), which
/// consults the world's authored-id -> entity map (populated as the node file
/// loads).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct NodeId {
    /// The node's UUID; nil when there is none.
    id: Uuid,
}

impl NodeId {
    /// No node: the nil UUID.
    pub const NIL: NodeId = NodeId { id: Uuid::nil() };

    /// The id of the node whose authored UUID is `uuid`.
    pub fn new(uuid: Uuid) -> NodeId {
        NodeId { id: uuid }
    }

    /// Parse a non-empty UUID string into a [`NodeId`], rejecting blank,
    /// malformed, and all-zero UUID values, matching C# `NodeId.Parse` and
    /// `NodeId.TryParse`.
    pub fn parse(value: &str) -> Result<NodeId, NodeIdParseError> {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            return Err(NodeIdParseError::Empty);
        }
        let uuid = Uuid::parse_str(trimmed).map_err(|_| NodeIdParseError::InvalidUuid)?;
        if uuid.is_nil() {
            return Err(NodeIdParseError::NilUuid);
        }
        Ok(NodeId::new(uuid))
    }

    /// The node's UUID (nil when [nil](NodeId::is_nil)).
    pub fn value(&self) -> Uuid {
        self.id
    }

    /// Whether this names no node (the nil UUID).
    pub fn is_nil(&self) -> bool {
        self.id.is_nil()
    }
}

impl Default for NodeId {
    fn default() -> NodeId {
        NodeId::NIL
    }
}

impl fmt::Display for NodeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_nil() {
            Ok(())
        } else {
            fmt::Display::fmt(&self.id, f)
        }
    }
}

impl FromStr for NodeId {
    type Err = NodeIdParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

/// The segment spelling the self node path.
const SELF_SEGMENT: &str = ".";

/// Why a candidate [`NodePath`] string is invalid.
#[derive(Clone, Copy, PartialEq, Eq, Debug, thiserror::Error)]
pub enum NodePathError {
    /// The path string was empty or whitespace-only.
    #[error("node path must not be empty")]
    Empty,
    /// The path started or ended with `/`.
    #[error("node path must not start or end with '/'")]
    LeadingOrTrailingSlash,
    /// The path contained an empty or whitespace-only segment (such as `//`).
    #[error("node path must not contain empty path segments")]
    EmptySegment,
    /// A multi-segment path contained a `.` self segment.
    #[error("node path must not contain self path segments")]
    EmbeddedSelfSegment,
}

/// Typed path through the live node hierarchy, the Rust twin of C# `NodePath`.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct NodePath {
    value: Cow<'static, str>,
}

impl NodePath {
    /// The self path (`.`).
    pub const THIS: Self = Self {
        value: Cow::Borrowed(SELF_SEGMENT),
    };

    /// Validate and construct a node path from a string.
    pub fn new(value: impl Into<String>) -> Result<Self, NodePathError> {
        let value = value.into();
        validate_node_path(&value)?;
        if value == SELF_SEGMENT {
            return Ok(Self::THIS);
        }
        Ok(Self {
            value: Cow::Owned(value),
        })
    }

    /// The validated path text.
    pub fn value(&self) -> &str {
        &self.value
    }

    /// Whether this path refers to the starting node itself (`.`).
    pub fn is_self(&self) -> bool {
        self.value.as_ref() == SELF_SEGMENT
    }
}

impl Default for NodePath {
    /// [`NodePath::THIS`], as an unset C# `NodePath` is.
    fn default() -> Self {
        Self::THIS
    }
}

impl AsRef<str> for NodePath {
    fn as_ref(&self) -> &str {
        self.value()
    }
}

impl fmt::Display for NodePath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.value())
    }
}

impl FromStr for NodePath {
    type Err = NodePathError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::new(s)
    }
}

impl TryFrom<&str> for NodePath {
    type Error = NodePathError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl TryFrom<String> for NodePath {
    type Error = NodePathError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

fn validate_node_path(path: &str) -> Result<(), NodePathError> {
    if path.trim().is_empty() {
        return Err(NodePathError::Empty);
    }
    if path == SELF_SEGMENT {
        return Ok(());
    }
    if path.starts_with('/') || path.ends_with('/') {
        return Err(NodePathError::LeadingOrTrailingSlash);
    }
    for segment in path.split('/') {
        if segment.trim().is_empty() {
            return Err(NodePathError::EmptySegment);
        }
        if segment == SELF_SEGMENT {
            return Err(NodePathError::EmbeddedSelfSegment);
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/reference.rs"]
mod tests;
