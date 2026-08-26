use uuid::Uuid;

use crate::error::NodeError;
use crate::file::{NodeData, NodeFile, NodeHeader, SerializedReferenceTable};
#[cfg(feature = "node-references")]
use crate::file::{SerializedReferenceEntry, MAX_SERIALIZED_REFERENCE_ID};
#[cfg(feature = "dimension-2d")]
use crate::file::TransformData2D;
#[cfg(feature = "dimension-3d")]
use crate::file::TransformData3D;

// ===========================================================================
// Primary binary format: archetype-aligned zero-copy layout
// ===========================================================================

/// Magic bytes identifying an Acacia node binary file.
const MAGIC: [u8; 4] = *b"ACND";

const TRANSFORM_KIND_3D: u8 = 3;
const TRANSFORM_KIND_2D: u8 = 2;
/// A general node carries no transform table of any kind.
const TRANSFORM_KIND_NONE: u8 = 0;

/// Parent slot of a node with no parent inside the file.
const NO_PARENT: u32 = u32::MAX;

// Optional node-record fields. A set bit means the field is stored on every
// record; a clear bit means every node in the file shares one value, so the
// reader substitutes it and the field costs nothing. The mask is constant for
// the file, so the record stride is computed once, at header parse.
//
// Seven of the nine default to the absent-or-zero constant they already used.
// `dimension` and `transform_kind` default to a value the header carries,
// because a file where every node is 2D shares a real entry rather than an
// absent one. Their per-node form stays reachable: a file that mixes kinds or
// dimensions simply sets the bit.
const FIELD_PARENT: u32 = 1 << 0;
const FIELD_TRANSFORM: u32 = 1 << 1;
const FIELD_SCRIPTS: u32 = 1 << 2;
const FIELD_ORDER: u32 = 1 << 3;
const FIELD_INSTANCE: u32 = 1 << 4;
const FIELD_OVERRIDES: u32 = 1 << 5;
const FIELD_DIMENSION: u32 = 1 << 6;
const FIELD_REFS: u32 = 1 << 7;
const FIELD_TRANSFORM_KIND: u32 = 1 << 8;
const FIELD_MASK_KNOWN: u32 = FIELD_PARENT
    | FIELD_TRANSFORM
    | FIELD_SCRIPTS
    | FIELD_ORDER
    | FIELD_INSTANCE
    | FIELD_OVERRIDES
    | FIELD_DIMENSION
    | FIELD_REFS
    | FIELD_TRANSFORM_KIND;

/// Fixed-size packed-file header (36 bytes).
#[repr(C, align(4))]
#[derive(Debug, Clone, Copy)]
struct BinaryHeader {
    magic: [u8; 4],
    node_count: u32,
    component_blob_count: u32,
    entry_count: u32,
    node_header_entry: u32,
    /// Which optional node-record fields this file stores per node.
    field_mask: u32,
    /// Dimension entry used by every node whose [`FIELD_DIMENSION`] bit is clear.
    default_dimension_entry: u32,
    /// Transform kind used by every node whose [`FIELD_TRANSFORM_KIND`] bit is
    /// clear.
    default_transform_kind: u32,
    /// Offset to the entry-offset table. The node table, the component table
    /// and the reference-data section all start where the preceding section
    /// ends, so this is the one section offset the reader cannot derive.
    entry_table_offset: u32,
}

const HEADER_SIZE: usize = core::mem::size_of::<BinaryHeader>();
const _: [(); 36] = [(); HEADER_SIZE];
const _: [(); 4] = [(); core::mem::align_of::<BinaryHeader>()];

/// Stride of a node record whose every optional field is defaulted away:
/// UUID, name entry, component count.
const BASE_NODE_RECORD_SIZE: usize = 24;

/// Where a file's node records actually sit, resolved once from the header.
#[derive(Debug, Clone, Copy)]
struct RecordLayout {
    mask: u32,
    stride: usize,
    default_dimension_entry: u32,
    default_transform_kind: u8,
}

impl RecordLayout {
    fn has(self, field: u32) -> bool {
        self.mask & field != 0
    }
}

/// Width of one node record under `mask`. Reader and writer both call this, so
/// the stride cannot drift between them.
fn node_record_stride(mask: u32) -> usize {
    // Every optional field is one `u32` wide but the transform kind, which is
    // one byte. Both counts are bounded by the mask, so this cannot overflow.
    let wide = [
        FIELD_PARENT,
        FIELD_TRANSFORM,
        FIELD_SCRIPTS,
        FIELD_ORDER,
        FIELD_INSTANCE,
        FIELD_OVERRIDES,
        FIELD_DIMENSION,
        FIELD_REFS,
    ]
    .iter()
    .filter(|field| mask & **field != 0)
    .count();
    BASE_NODE_RECORD_SIZE + wide * ENTRY_SIZE + usize::from(mask & FIELD_TRANSFORM_KIND != 0)
}

/// Node record as the reader sees it: every optional field materialized, from
/// the record itself or from the file-wide default. The stored form is
/// narrower and its width varies per file, so this is a decoded value rather
/// than a picture of the bytes.
#[derive(Debug, Clone, Copy)]
struct BinaryNodeRecord {
    /// Node UUID (16 bytes).
    uuid: [u8; 16],
    /// Index of the parent's record, or [`NO_PARENT`].
    parent_index: u32,
    /// Entry containing the node name.
    name_entry: u32,
    /// Number of component blobs for this node. They begin where the previous
    /// node's blobs ended, so the start index is not stored.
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
    /// Byte length of this node's encoded reference table; zero means absent.
    /// The table begins where the previous node's table ended, so the offset
    /// is not stored.
    refs_len: u32,
    /// Transform payload kind: 3 = TransformData3D, 2 = TransformData2D,
    /// 0 = no transform table. Selects which transform table to decode; it does
    /// not determine the node's dimension.
    transform_kind: u8,
}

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
