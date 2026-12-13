// ===========================================================================
// Primary binary format: archetype-aligned zero-copy layout
// ===========================================================================

/// Magic bytes identifying an Acacia node binary file.
pub(super) const MAGIC: [u8; 4] = *b"ACND";

pub(super) const TRANSFORM_KIND_3D: u8 = 3;
pub(super) const TRANSFORM_KIND_2D: u8 = 2;
/// A general node carries no transform table of any kind.
pub(super) const TRANSFORM_KIND_NONE: u8 = 0;

/// Parent slot of a node with no parent inside the file.
pub(super) const NO_PARENT: u32 = u32::MAX;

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
pub(super) const FIELD_PARENT: u32 = 1 << 0;
pub(super) const FIELD_TRANSFORM: u32 = 1 << 1;
pub(super) const FIELD_SCRIPTS: u32 = 1 << 2;
pub(super) const FIELD_ORDER: u32 = 1 << 3;
pub(super) const FIELD_INSTANCE: u32 = 1 << 4;
pub(super) const FIELD_OVERRIDES: u32 = 1 << 5;
pub(super) const FIELD_DIMENSION: u32 = 1 << 6;
pub(super) const FIELD_REFS: u32 = 1 << 7;
pub(super) const FIELD_TRANSFORM_KIND: u32 = 1 << 8;
pub(super) const FIELD_MASK_KNOWN: u32 = FIELD_PARENT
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
pub(super) struct BinaryHeader {
    pub(super) magic: [u8; 4],
    pub(super) node_count: u32,
    pub(super) component_blob_count: u32,
    pub(super) entry_count: u32,
    pub(super) node_header_entry: u32,
    /// Which optional node-record fields this file stores per node.
    pub(super) field_mask: u32,
    /// Dimension entry used by every node whose [`FIELD_DIMENSION`] bit is clear.
    pub(super) default_dimension_entry: u32,
    /// Transform kind used by every node whose [`FIELD_TRANSFORM_KIND`] bit is
    /// clear.
    pub(super) default_transform_kind: u32,
    /// Offset to the entry-offset table. The node table, the component table
    /// and the reference-data section all start where the preceding section
    /// ends, so this is the one section offset the reader cannot derive.
    pub(super) entry_table_offset: u32,
}

pub(super) const HEADER_SIZE: usize = core::mem::size_of::<BinaryHeader>();
const _: [(); 36] = [(); HEADER_SIZE];
const _: [(); 4] = [(); core::mem::align_of::<BinaryHeader>()];

/// Stride of a node record whose every optional field is defaulted away:
/// UUID, name entry, component count.
pub(super) const BASE_NODE_RECORD_SIZE: usize = 24;

/// Where a file's node records actually sit, resolved once from the header.
#[derive(Debug, Clone, Copy)]
pub(super) struct RecordLayout {
    pub(super) mask: u32,
    pub(super) stride: usize,
    pub(super) default_dimension_entry: u32,
    pub(super) default_transform_kind: u8,
}

impl RecordLayout {
    pub(super) fn has(self, field: u32) -> bool {
        self.mask & field != 0
    }
}

/// Width of one node record under `mask`. Reader and writer both call this, so
/// the stride cannot drift between them.
pub(super) fn node_record_stride(mask: u32) -> usize {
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
pub(super) struct BinaryNodeRecord {
    /// Node UUID (16 bytes).
    pub(super) uuid: [u8; 16],
    /// Index of the parent's record, or [`NO_PARENT`].
    pub(super) parent_index: u32,
    /// Entry containing the node name.
    pub(super) name_entry: u32,
    /// Number of component blobs for this node. They begin where the previous
    /// node's blobs ended, so the start index is not stored.
    pub(super) component_count: u32,
    /// Sibling order.
    pub(super) order: i32,
    /// Entry containing the encoded transform, or [`u32::MAX`] if absent.
    pub(super) transform_entry: u32,
    /// Entry containing the scripts table, or [`u32::MAX`] if absent.
    pub(super) scripts_entry: u32,
    /// Entry containing the instance path, or [`u32::MAX`] if absent.
    pub(super) instance_entry: u32,
    /// Entry containing encoded overrides, or [`u32::MAX`] if absent.
    pub(super) overrides_entry: u32,
    /// Entry containing the authored dimension, or [`u32::MAX`] if absent.
    /// The marker is stored explicitly rather than derived from
    /// `transform_kind` so a transformless dimensional node survives
    /// round-trip.
    pub(super) dimension_entry: u32,
    /// Byte length of this node's encoded reference table; zero means absent.
    /// The table begins where the previous node's table ended, so the offset
    /// is not stored.
    pub(super) refs_len: u32,
    /// Transform payload kind: 3 = TransformData3D, 2 = TransformData2D,
    /// 0 = no transform table. Selects which transform table to decode; it does
    /// not determine the node's dimension.
    pub(super) transform_kind: u8,
}

/// Component blob descriptor.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub(super) struct BinaryComponentBlob {
    /// Entry containing the component type name.
    pub(super) type_name_entry: u32,
    /// Entry containing the encoded component data.
    pub(super) data_entry: u32,
}

pub(super) const COMPONENT_BLOB_SIZE: usize = core::mem::size_of::<BinaryComponentBlob>();
const _: [(); 8] = [(); COMPONENT_BLOB_SIZE];
pub(super) const ENTRY_SIZE: usize = core::mem::size_of::<u32>();
const _: [(); 4] = [(); ENTRY_SIZE];
pub(super) const ABSENT_ENTRY: u32 = u32::MAX;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub(super) const VALUE_REFERENCE_BIT: u32 = 1 << 31;
