use acacia_binary::binary_value;
use uuid::Uuid;

use crate::error::NodeError;
use crate::file::{
    NodeData, NodeFile, NodeHeader, SerializedReferenceEntry, SerializedReferenceTable,
    MAX_SERIALIZED_REFERENCE_ID,
};
#[cfg(feature = "dimension-2d")]
use crate::file::TransformData2D;
#[cfg(feature = "dimension-3d")]
use crate::file::TransformData3D;

// ===========================================================================
// Primary binary format: archetype-aligned zero-copy layout
// ===========================================================================

/// Magic bytes identifying an Acacia node binary file.
const MAGIC: [u8; 4] = *b"ACND";
/// The sole supported packed-node format. Packed files are build artifacts,
/// so changing their layout replaces this format in place instead of adding a
/// second reader or a migration generation.
const BINARY_FORMAT: u32 = 1;

const TRANSFORM_KIND_3D: u8 = 3;
const TRANSFORM_KIND_2D: u8 = 2;
/// A general node carries no transform table of any kind.
const TRANSFORM_KIND_NONE: u8 = 0;

/// Fixed-size packed-file header (40 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct BinaryHeader {
    magic: [u8; 4],
    version: u32,
    node_count: u32,
    component_blob_count: u32,
    string_table_offset: u64,
    /// Offset to the serialized node header (binary_value-encoded).
    node_header_offset: u64,
    /// Offset to the concatenated per-node serialized-reference blobs.
    reference_data_offset: u64,
}

const HEADER_SIZE: usize = core::mem::size_of::<BinaryHeader>();

/// Fixed-stride node record.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct BinaryNodeRecord {
    /// Node UUID (16 bytes).
    uuid: [u8; 16],
    /// Parent UUID (16 bytes); all zeros if no parent.
    parent_uuid: [u8; 16],
    /// Offset into the string table for the node name.
    name_offset: u32,
    /// Length of the node name in bytes.
    name_len: u32,
    /// Start index into the component blob array.
    component_start: u32,
    /// Number of component blobs for this node.
    component_count: u32,
    /// Sibling order.
    order: i32,
    /// Offset into string table for the binary_value-encoded transform.
    transform_offset: u32,
    /// Length of the transform payload in bytes.
    transform_len: u32,
    /// Offset into the string table for the binary-value scripts table (0 if none).
    scripts_offset: u32,
    /// Length of the scripts payload in bytes.
    scripts_len: u32,
    /// Offset into string table for instance path (0 if none).
    instance_offset: u32,
    /// Length of instance path string.
    instance_len: u32,
    /// Offset into string table for binary_value-encoded overrides (0 if none).
    overrides_offset: u32,
    /// Length of the overrides payload in bytes.
    overrides_len: u32,
    /// Offset into string table for the authored `dimension` key (0 if absent).
    dimension_offset: u32,
    /// Length of the authored `dimension` key string. Zero is structurally
    /// representable but rejected by node validation. The marker is stored
    /// explicitly rather than derived from `transform_kind` so a transformless
    /// dimensional node survives round-trip.
    dimension_len: u32,
    /// Offset into the reference-data section for this node's table.
    refs_offset: u32,
    /// Byte length of this node's encoded reference table; zero means absent.
    refs_len: u32,
    /// Transform payload kind: 3 = TransformData3D, 2 = TransformData2D,
    /// 0 = no transform table. Selects which transform table to decode; it does
    /// not determine the node's dimension.
    transform_kind: u8,
    _pad: [u8; 3],
}

const NODE_RECORD_SIZE: usize = core::mem::size_of::<BinaryNodeRecord>();

/// Component blob descriptor (variable-size payload follows the table).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct BinaryComponentBlob {
    /// Offset into string table for the component type name.
    type_name_offset: u32,
    /// Length of type name.
    type_name_len: u32,
    /// Offset into string table for the binary_value-encoded component data.
    data_offset: u32,
    /// Length of the component data.
    data_len: u32,
}

const COMPONENT_BLOB_SIZE: usize = core::mem::size_of::<BinaryComponentBlob>();
