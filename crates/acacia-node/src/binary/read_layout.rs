use alloc::vec::Vec;

use uuid::Uuid;

use super::layout::{
    ABSENT_ENTRY, BinaryComponentBlob, BinaryHeader, BinaryNodeRecord, COMPONENT_BLOB_SIZE, FIELD_DIMENSION,
    FIELD_INSTANCE, FIELD_MASK_KNOWN, FIELD_ORDER, FIELD_OVERRIDES, FIELD_PARENT, FIELD_REFS, FIELD_SCRIPTS,
    FIELD_TRANSFORM, FIELD_TRANSFORM_KIND, HEADER_SIZE, NO_PARENT, RecordLayout, node_record_stride,
};
use super::read_fault::ReadFault;

pub(super) fn read_binary_header(data: &[u8]) -> Result<BinaryHeader, ReadFault<'_>> {
    if data.len() < HEADER_SIZE {
        return Err(ReadFault::Static("file too small for header"));
    }
    let mut cursor = LayoutCursor::new(&data[..HEADER_SIZE], 0);
    let header = BinaryHeader {
        magic: cursor.read_array("header magic")?,
        node_count: cursor.read_u32("node count")?,
        component_blob_count: cursor.read_u32("component blob count")?,
        entry_count: cursor.read_u32("entry count")?,
        node_header_entry: cursor.read_u32("node header entry")?,
        field_mask: cursor.read_u32("field mask")?,
        default_dimension_entry: cursor.read_u32("default dimension entry")?,
        default_transform_kind: cursor.read_u32("default transform kind")?,
        entry_table_offset: cursor.read_u32("entry table offset")?,
    };
    cursor.finish("header")?;
    Ok(header)
}

/// Resolve the record stride and the file-wide field defaults. Done once, so
/// no node record re-derives its own width.
pub(super) fn read_record_layout<'a>(header: &BinaryHeader) -> Result<RecordLayout, ReadFault<'a>> {
    let mask = header.field_mask;
    if mask & !FIELD_MASK_KNOWN != 0 {
        return Err(ReadFault::UnknownFieldMaskBits { mask });
    }
    let default_transform_kind =
        u8::try_from(header.default_transform_kind).map_err(|_| ReadFault::DefaultTransformKindOutOfRange {
            kind: header.default_transform_kind,
        })?;

    Ok(RecordLayout {
        mask,
        stride: node_record_stride(mask),
        default_dimension_entry: header.default_dimension_entry,
        default_transform_kind,
    })
}

/// Read one record. Fields appear in a fixed order, so walking the present ones
/// in that order lands on each of them without consulting an offset table; the
/// terminating `finish` proves the record consumed its whole stride.
pub(super) fn read_node_record<'a>(
    data: &'a [u8],
    offset: usize,
    layout: RecordLayout,
) -> Result<BinaryNodeRecord, ReadFault<'a>> {
    let end = offset
        .checked_add(layout.stride)
        .ok_or(ReadFault::Static("node record end overflows"))?;
    let bytes = data
        .get(offset..end)
        .ok_or(ReadFault::NodeRecordExceedsTable { offset })?;
    let mut cursor = LayoutCursor::new(bytes, offset);
    let uuid = cursor.read_array("node UUID")?;
    let parent_index = if layout.has(FIELD_PARENT) {
        cursor.read_u32("parent index")?
    } else {
        NO_PARENT
    };
    let name_entry = cursor.read_u32("name entry")?;
    let component_count = cursor.read_u32("component count")?;
    let transform_entry = if layout.has(FIELD_TRANSFORM) {
        cursor.read_u32("transform entry")?
    } else {
        ABSENT_ENTRY
    };
    let scripts_entry = if layout.has(FIELD_SCRIPTS) {
        cursor.read_u32("scripts entry")?
    } else {
        ABSENT_ENTRY
    };
    let order = if layout.has(FIELD_ORDER) {
        cursor.read_i32("node order")?
    } else {
        0
    };
    let instance_entry = if layout.has(FIELD_INSTANCE) {
        cursor.read_u32("instance entry")?
    } else {
        ABSENT_ENTRY
    };
    let overrides_entry = if layout.has(FIELD_OVERRIDES) {
        cursor.read_u32("overrides entry")?
    } else {
        ABSENT_ENTRY
    };
    let dimension_entry = if layout.has(FIELD_DIMENSION) {
        cursor.read_u32("dimension entry")?
    } else {
        layout.default_dimension_entry
    };
    let refs_len = if layout.has(FIELD_REFS) {
        cursor.read_u32("references length")?
    } else {
        0
    };
    let transform_kind = if layout.has(FIELD_TRANSFORM_KIND) {
        cursor.read_u8("transform kind")?
    } else {
        layout.default_transform_kind
    };
    cursor.finish("node record")?;
    Ok(BinaryNodeRecord {
        uuid,
        parent_index,
        name_entry,
        component_count,
        order,
        transform_entry,
        scripts_entry,
        instance_entry,
        overrides_entry,
        dimension_entry,
        refs_len,
        transform_kind,
    })
}

/// Resolve a parent slot to the parent's UUID. Records are fixed-stride, so the
/// parent's UUID is read straight out of the node table without materializing
/// an index.
pub(super) fn read_parent_uuid<'a>(
    data: &'a [u8],
    node_table_offset: usize,
    node_count: usize,
    layout: RecordLayout,
    node: Uuid,
    parent_index: u32,
) -> Result<Option<Uuid>, ReadFault<'a>> {
    if parent_index == NO_PARENT {
        return Ok(None);
    }
    let index = usize::try_from(parent_index)
        .ok()
        .filter(|index| *index < node_count)
        .ok_or(ReadFault::ParentIndexOutOfRange {
            node,
            index: parent_index,
        })?;
    let offset = index
        .checked_mul(layout.stride)
        .and_then(|record| node_table_offset.checked_add(record))
        .ok_or(ReadFault::EndOverflow { label: "parent record" })?;
    let bytes = offset
        .checked_add(16)
        .and_then(|end| data.get(offset..end))
        .ok_or(ReadFault::NodeRecordExceedsTable { offset })?;
    let uuid: [u8; 16] = bytes.try_into().map_err(|_| ReadFault::ExpectedBytes {
        expected: 16,
        label: "parent UUID",
    })?;
    Ok(Some(Uuid::from_bytes(uuid)))
}

pub(super) fn read_component_blobs(
    data: &[u8],
    offset: usize,
    count: usize,
) -> Result<Vec<BinaryComponentBlob>, ReadFault<'_>> {
    let table_len = count
        .checked_mul(COMPONENT_BLOB_SIZE)
        .ok_or(ReadFault::Static("component table size overflows"))?;
    let end = offset
        .checked_add(table_len)
        .ok_or(ReadFault::Static("component table end overflows"))?;
    let bytes = data
        .get(offset..end)
        .ok_or(ReadFault::ComponentTableExceedsData { end, len: data.len() })?;
    let mut cursor = LayoutCursor::new(bytes, offset);
    let mut blobs = Vec::with_capacity(count);
    for _ in 0..count {
        blobs.push(BinaryComponentBlob {
            type_name_entry: cursor.read_u32("component type entry")?,
            data_entry: cursor.read_u32("component data entry")?,
        });
    }
    cursor.finish("component table")?;
    Ok(blobs)
}

struct LayoutCursor<'a> {
    bytes: &'a [u8],
    base_offset: usize,
    position: usize,
}

impl<'a> LayoutCursor<'a> {
    fn new(bytes: &'a [u8], base_offset: usize) -> Self {
        Self {
            bytes,
            base_offset,
            position: 0,
        }
    }

    fn read_array<const N: usize>(&mut self, label: &'static str) -> Result<[u8; N], ReadFault<'a>> {
        self.read_bytes(N, label)?
            .try_into()
            .map_err(|_| ReadFault::ExpectedBytes { expected: N, label })
    }

    fn read_u8(&mut self, label: &'static str) -> Result<u8, ReadFault<'a>> {
        Ok(self.read_bytes(1, label)?[0])
    }

    fn read_u32(&mut self, label: &'static str) -> Result<u32, ReadFault<'a>> {
        Ok(u32::from_le_bytes(self.read_array(label)?))
    }

    fn read_i32(&mut self, label: &'static str) -> Result<i32, ReadFault<'a>> {
        Ok(i32::from_le_bytes(self.read_array(label)?))
    }

    fn read_bytes(&mut self, len: usize, label: &'static str) -> Result<&'a [u8], ReadFault<'a>> {
        let absolute = self
            .base_offset
            .checked_add(self.position)
            .ok_or(ReadFault::BytePositionOverflow { label })?;
        let end = self
            .position
            .checked_add(len)
            .ok_or(ReadFault::LabelRangeOverflow { label })?;
        let bytes = self
            .bytes
            .get(self.position..end)
            .ok_or(ReadFault::TruncatedLabel { at: absolute, label })?;
        self.position = end;
        Ok(bytes)
    }

    fn finish(&self, label: &'static str) -> Result<(), ReadFault<'a>> {
        if self.position != self.bytes.len() {
            return Err(ReadFault::UnreadBytes {
                label,
                count: self.bytes.len() - self.position,
            });
        }
        Ok(())
    }
}
