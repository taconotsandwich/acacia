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
#[repr(C, align(8))]
#[derive(Debug, Clone, Copy)]
struct BinaryHeader {
    magic: [u8; 4],
    version: u32,
    node_count: u32,
    component_blob_count: u32,
    entry_count: u32,
    node_header_entry: u32,
    /// Offset to the concatenated per-node serialized-reference blobs.
    reference_data_offset: u64,
    /// Offset to the entry-offset table.
    entry_table_offset: u64,
}

const HEADER_SIZE: usize = core::mem::size_of::<BinaryHeader>();
const _: [(); 40] = [(); HEADER_SIZE];
const _: [(); 8] = [(); core::mem::align_of::<BinaryHeader>()];

/// Fixed-stride node record.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct BinaryNodeRecord {
    /// Node UUID (16 bytes).
    uuid: [u8; 16],
    /// Parent UUID (16 bytes); all zeros if no parent.
    parent_uuid: [u8; 16],
    /// Entry containing the node name.
    name_entry: u32,
    /// Start index into the component blob array.
    component_start: u32,
    /// Number of component blobs for this node.
    component_count: u32,
    /// Sibling order.
    order: i32,
    /// Entry containing the encoded transform, or [`u32::MAX`] if absent.
    transform_entry: u32,
    /// Entry containing the scripts table, or [`u32::MAX`] if absent.
    scripts_entry: u32,
    /// Entry containing the instance path, or [`u32::MAX`] if absent.
    instance_entry: u32,
    /// Entry containing encoded overrides, or [`u32::MAX`] if absent.
    overrides_entry: u32,
    /// Entry containing the authored dimension, or [`u32::MAX`] if absent.
    /// The marker is stored explicitly rather than derived from
    /// `transform_kind` so a transformless dimensional node survives
    /// round-trip.
    dimension_entry: u32,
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
const _: [(); 80] = [(); NODE_RECORD_SIZE];

/// Component blob descriptor.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct BinaryComponentBlob {
    /// Entry containing the component type name.
    type_name_entry: u32,
    /// Entry containing the encoded component data.
    data_entry: u32,
}

const COMPONENT_BLOB_SIZE: usize = core::mem::size_of::<BinaryComponentBlob>();
const _: [(); 8] = [(); COMPONENT_BLOB_SIZE];
const ENTRY_SIZE: usize = core::mem::size_of::<u32>();
const _: [(); 4] = [(); ENTRY_SIZE];
const ABSENT_ENTRY: u32 = u32::MAX;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
const VALUE_REFERENCE_BIT: u32 = 1 << 31;
