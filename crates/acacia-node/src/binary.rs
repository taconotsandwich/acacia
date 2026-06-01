use uuid::Uuid;

use crate::error::NodeError;
use crate::file::{NodeData, NodeFile, NodeHeader, Transform3DData};

// ===========================================================================
// Primary binary format: archetype-aligned zero-copy layout
// ===========================================================================

/// Magic bytes identifying an Acacia node binary file.
const MAGIC: [u8; 4] = *b"ACND";
/// Current binary format version.
const FORMAT_VERSION: u32 = 1;

/// Fixed-size file header (32 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct BinaryHeader {
    magic: [u8; 4],
    version: u32,
    node_count: u32,
    component_blob_count: u32,
    string_table_offset: u64,
    /// Offset to the serialized node header (TOML-encoded).
    node_header_offset: u64,
}

const HEADER_SIZE: usize = std::mem::size_of::<BinaryHeader>();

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
    /// Offset into string table for the TOML-encoded transform.
    transform_offset: u32,
    /// Length of the transform TOML string.
    transform_len: u32,
    /// Offset into string table for scripts TOML (0 if none).
    scripts_offset: u32,
    /// Length of scripts TOML string.
    scripts_len: u32,
    /// Offset into string table for instance path (0 if none).
    instance_offset: u32,
    /// Length of instance path string.
    instance_len: u32,
    /// Offset into string table for overrides TOML (0 if none).
    overrides_offset: u32,
    /// Length of overrides TOML string.
    overrides_len: u32,
    _pad: [u8; 4],
}

const NODE_RECORD_SIZE: usize = std::mem::size_of::<BinaryNodeRecord>();

/// Component blob descriptor (variable-size payload follows the table).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct BinaryComponentBlob {
    /// Offset into string table for the component type name.
    type_name_offset: u32,
    /// Length of type name.
    type_name_len: u32,
    /// Offset into string table for the TOML-encoded component data.
    data_offset: u32,
    /// Length of the component data.
    data_len: u32,
}

const COMPONENT_BLOB_SIZE: usize = std::mem::size_of::<BinaryComponentBlob>();

/// Serialize a `NodeFile` to the archetype-aligned binary format.
///
/// Layout:
/// 1. Fixed-size header (magic, version, counts, offsets)
/// 2. Node table: fixed-stride records
/// 3. Component blob descriptors
/// 4. Node header (TOML-encoded string)
/// 5. String table: concatenated null-terminated strings
pub fn write_binary(tree: &NodeFile) -> Result<Vec<u8>, NodeError> {
    // Fail-fast: the foundation ACND binary format (version 1) carries a
    // single 3D transform per node. 2D entities cannot be losslessly encoded
    // in v1 without a dimension discriminator + variable-width transform
    // region. The sprite/tilemap T1 branches that need 2D in binary will
    // extend the format with a `dim` byte; until then, save 2D node files as
    // TOML only.
    for node in &tree.nodes {
        if node.transform_2d.is_some() {
            return Err(NodeError::BinarySer(format!(
                "node {} has [node.transform_2d]; ACND binary format v1 supports 3D only — save as TOML",
                node.id
            )));
        }
    }

    let mut string_table = StringTableBuilder::new();

    // Pre-compute all string table entries.
    let mut node_records = Vec::with_capacity(tree.nodes.len());
    let mut component_blobs = Vec::new();

    for node in &tree.nodes {
        let name_entry = string_table.add(&node.name);

        // Serialize transform as inline TOML.
        let transform_toml =
            toml::to_string(&node.transform_3d).map_err(|e| NodeError::BinarySer(e.to_string()))?;
        let transform_entry = string_table.add(&transform_toml);

        // Scripts TOML.
        let scripts_entry = if node.scripts.is_empty() {
            StringEntry { offset: 0, len: 0 }
        } else {
            let s =
                toml::to_string(&node.scripts).map_err(|e| NodeError::BinarySer(e.to_string()))?;
            string_table.add(&s)
        };

        // Instance path.
        let instance_entry = match &node.instance {
            Some(path) => string_table.add(path),
            None => StringEntry { offset: 0, len: 0 },
        };

        // Overrides TOML.
        let overrides_entry = match &node.overrides {
            Some(table) => {
                let s = toml::to_string(table).map_err(|e| NodeError::BinarySer(e.to_string()))?;
                string_table.add(&s)
            }
            None => StringEntry { offset: 0, len: 0 },
        };

        let component_start = component_blobs.len() as u32;
        for (comp_name, comp_value) in &node.components {
            let type_name_entry = string_table.add(comp_name);
            let comp_toml =
                toml::to_string(comp_value).map_err(|e| NodeError::BinarySer(e.to_string()))?;
            let data_entry = string_table.add(&comp_toml);
            component_blobs.push(BinaryComponentBlob {
                type_name_offset: type_name_entry.offset as u32,
                type_name_len: type_name_entry.len as u32,
                data_offset: data_entry.offset as u32,
                data_len: data_entry.len as u32,
            });
        }
        let component_count = component_blobs.len() as u32 - component_start;

        let parent_bytes = match node.parent {
            Some(p) => *p.as_bytes(),
            None => [0u8; 16],
        };

        node_records.push(BinaryNodeRecord {
            uuid: *node.id.as_bytes(),
            parent_uuid: parent_bytes,
            name_offset: name_entry.offset as u32,
            name_len: name_entry.len as u32,
            component_start,
            component_count,
            order: node.order,
            transform_offset: transform_entry.offset as u32,
            transform_len: transform_entry.len as u32,
            scripts_offset: scripts_entry.offset as u32,
            scripts_len: scripts_entry.len as u32,
            instance_offset: instance_entry.offset as u32,
            instance_len: instance_entry.len as u32,
            overrides_offset: overrides_entry.offset as u32,
            overrides_len: overrides_entry.len as u32,
            _pad: [0u8; 4],
        });
    }

    // Serialize node header as TOML string.
    let node_header_toml =
        toml::to_string(&tree.header).map_err(|e| NodeError::BinarySer(e.to_string()))?;

    // Calculate offsets.
    let node_table_offset = HEADER_SIZE;
    let component_table_offset = node_table_offset + node_records.len() * NODE_RECORD_SIZE;
    let node_header_data_offset =
        component_table_offset + component_blobs.len() * COMPONENT_BLOB_SIZE;
    let string_table_offset = node_header_data_offset + node_header_toml.len();

    let total_size = string_table_offset + string_table.data.len();
    let mut buf = Vec::with_capacity(total_size);

    // 1. Write header.
    let header = BinaryHeader {
        magic: MAGIC,
        version: FORMAT_VERSION,
        node_count: node_records.len() as u32,
        component_blob_count: component_blobs.len() as u32,
        string_table_offset: string_table_offset as u64,
        node_header_offset: node_header_data_offset as u64,
    };
    buf.extend_from_slice(&header.magic);
    buf.extend_from_slice(&header.version.to_le_bytes());
    buf.extend_from_slice(&header.node_count.to_le_bytes());
    buf.extend_from_slice(&header.component_blob_count.to_le_bytes());
    buf.extend_from_slice(&header.string_table_offset.to_le_bytes());
    buf.extend_from_slice(&header.node_header_offset.to_le_bytes());

    // 2. Write node records.
    for rec in &node_records {
        buf.extend_from_slice(&rec.uuid);
        buf.extend_from_slice(&rec.parent_uuid);
        buf.extend_from_slice(&rec.name_offset.to_le_bytes());
        buf.extend_from_slice(&rec.name_len.to_le_bytes());
        buf.extend_from_slice(&rec.component_start.to_le_bytes());
        buf.extend_from_slice(&rec.component_count.to_le_bytes());
        buf.extend_from_slice(&rec.order.to_le_bytes());
        buf.extend_from_slice(&rec.transform_offset.to_le_bytes());
        buf.extend_from_slice(&rec.transform_len.to_le_bytes());
        buf.extend_from_slice(&rec.scripts_offset.to_le_bytes());
        buf.extend_from_slice(&rec.scripts_len.to_le_bytes());
        buf.extend_from_slice(&rec.instance_offset.to_le_bytes());
        buf.extend_from_slice(&rec.instance_len.to_le_bytes());
        buf.extend_from_slice(&rec.overrides_offset.to_le_bytes());
        buf.extend_from_slice(&rec.overrides_len.to_le_bytes());
        buf.extend_from_slice(&rec._pad);
    }

    // 3. Write component blob descriptors.
    for blob in &component_blobs {
        buf.extend_from_slice(&blob.type_name_offset.to_le_bytes());
        buf.extend_from_slice(&blob.type_name_len.to_le_bytes());
        buf.extend_from_slice(&blob.data_offset.to_le_bytes());
        buf.extend_from_slice(&blob.data_len.to_le_bytes());
    }

    // 4. Write node header TOML.
    buf.extend_from_slice(node_header_toml.as_bytes());

    // 5. Write string table.
    buf.extend_from_slice(&string_table.data);

    debug_assert_eq!(buf.len(), total_size);

    Ok(buf)
}

/// Deserialize a `NodeFile` from the archetype-aligned binary format.
pub fn read_binary(data: &[u8]) -> Result<NodeFile, NodeError> {
    if data.len() < HEADER_SIZE {
        return Err(NodeError::BinaryDe("file too small for header".into()));
    }

    // Parse header.
    let magic = &data[0..4];
    if magic != MAGIC {
        return Err(NodeError::BinaryDe("invalid magic bytes".into()));
    }

    let version = u32::from_le_bytes(data[4..8].try_into().unwrap());
    if version != FORMAT_VERSION {
        return Err(NodeError::BinaryDe(format!(
            "unsupported format version: {}",
            version
        )));
    }

    let node_count = u32::from_le_bytes(data[8..12].try_into().unwrap()) as usize;
    let component_blob_count = u32::from_le_bytes(data[12..16].try_into().unwrap()) as usize;
    let string_table_offset = u64::from_le_bytes(data[16..24].try_into().unwrap()) as usize;
    let node_header_offset = u64::from_le_bytes(data[24..32].try_into().unwrap()) as usize;

    // Validate that the string table offset falls within the data.
    if string_table_offset > data.len() {
        return Err(NodeError::BinaryDe(format!(
            "string_table_offset ({}) exceeds data length ({})",
            string_table_offset,
            data.len()
        )));
    }

    // Validate that the node header offset falls within the data.
    if node_header_offset > data.len() {
        return Err(NodeError::BinaryDe(format!(
            "node_header_offset ({}) exceeds data length ({})",
            node_header_offset,
            data.len()
        )));
    }

    // Validate that the node table fits within the data.
    let node_table_end_offset = HEADER_SIZE + node_count * NODE_RECORD_SIZE;
    if node_table_end_offset > data.len() {
        return Err(NodeError::BinaryDe(format!(
            "node table end ({}) exceeds data length ({})",
            node_table_end_offset,
            data.len()
        )));
    }

    // Validate that the component table fits within the data.
    let component_table_end_offset =
        node_table_end_offset + component_blob_count * COMPONENT_BLOB_SIZE;
    if component_table_end_offset > data.len() {
        return Err(NodeError::BinaryDe(format!(
            "component table end ({}) exceeds data length ({})",
            component_table_end_offset,
            data.len()
        )));
    }

    let string_table = &data[string_table_offset..];

    // Parse node header TOML.
    let node_header_end = string_table_offset;
    let node_header_bytes = &data[node_header_offset..node_header_end];
    let node_header_str =
        std::str::from_utf8(node_header_bytes).map_err(|e| NodeError::BinaryDe(e.to_string()))?;
    let node_header: NodeHeader = toml::from_str(node_header_str)
        .map_err(|e| NodeError::BinaryDe(format!("node header TOML: {}", e)))?;

    // Parse component blob descriptors.
    let node_table_end = HEADER_SIZE + node_count * NODE_RECORD_SIZE;
    let mut comp_blobs = Vec::with_capacity(component_blob_count);
    let mut comp_offset = node_table_end;
    for _ in 0..component_blob_count {
        let type_name_offset =
            u32::from_le_bytes(data[comp_offset..comp_offset + 4].try_into().unwrap()) as usize;
        let type_name_len =
            u32::from_le_bytes(data[comp_offset + 4..comp_offset + 8].try_into().unwrap()) as usize;
        let data_offset =
            u32::from_le_bytes(data[comp_offset + 8..comp_offset + 12].try_into().unwrap())
                as usize;
        let data_len =
            u32::from_le_bytes(data[comp_offset + 12..comp_offset + 16].try_into().unwrap())
                as usize;
        comp_blobs.push((type_name_offset, type_name_len, data_offset, data_len));
        comp_offset += COMPONENT_BLOB_SIZE;
    }

    // Parse nodes.
    let mut nodes = Vec::with_capacity(node_count);
    let mut offset = HEADER_SIZE;

    for _ in 0..node_count {
        let uuid_bytes: [u8; 16] = data[offset..offset + 16].try_into().unwrap();
        let uuid = Uuid::from_bytes(uuid_bytes);
        offset += 16;

        let parent_bytes: [u8; 16] = data[offset..offset + 16].try_into().unwrap();
        let parent = if parent_bytes == [0u8; 16] {
            None
        } else {
            Some(Uuid::from_bytes(parent_bytes))
        };
        offset += 16;

        let name_off = u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap()) as usize;
        let name_len =
            u32::from_le_bytes(data[offset + 4..offset + 8].try_into().unwrap()) as usize;
        offset += 8;

        let comp_start = u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap()) as usize;
        let comp_count =
            u32::from_le_bytes(data[offset + 4..offset + 8].try_into().unwrap()) as usize;
        offset += 8;

        let order = i32::from_le_bytes(data[offset..offset + 4].try_into().unwrap());
        offset += 4;

        let transform_off =
            u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap()) as usize;
        let transform_len =
            u32::from_le_bytes(data[offset + 4..offset + 8].try_into().unwrap()) as usize;
        offset += 8;

        let scripts_off = u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap()) as usize;
        let scripts_len =
            u32::from_le_bytes(data[offset + 4..offset + 8].try_into().unwrap()) as usize;
        offset += 8;

        let instance_off =
            u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap()) as usize;
        let instance_len =
            u32::from_le_bytes(data[offset + 4..offset + 8].try_into().unwrap()) as usize;
        offset += 8;

        let overrides_off =
            u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap()) as usize;
        let overrides_len =
            u32::from_le_bytes(data[offset + 4..offset + 8].try_into().unwrap()) as usize;
        offset += 8;

        // Skip padding.
        offset += 4;

        let name = read_string(string_table, name_off, name_len)?;

        let transform_str = read_string(string_table, transform_off, transform_len)?;
        let transform_3d: Transform3DData = toml::from_str(&transform_str)
            .map_err(|e| NodeError::BinaryDe(format!("transform TOML: {}", e)))?;

        let scripts = if scripts_len == 0 {
            toml::Table::new()
        } else {
            let s = read_string(string_table, scripts_off, scripts_len)?;
            s.parse::<toml::Table>()
                .map_err(|e| NodeError::BinaryDe(format!("scripts TOML: {}", e)))?
        };

        let instance = if instance_len == 0 {
            None
        } else {
            Some(read_string(string_table, instance_off, instance_len)?)
        };

        let overrides = if overrides_len == 0 {
            None
        } else {
            let s = read_string(string_table, overrides_off, overrides_len)?;
            Some(
                s.parse::<toml::Table>()
                    .map_err(|e| NodeError::BinaryDe(format!("overrides TOML: {}", e)))?,
            )
        };

        // Validate that comp_start + comp_count doesn't exceed the component blob count.
        if comp_start + comp_count > comp_blobs.len() {
            return Err(NodeError::BinaryDe(format!(
                "node component range [{}..{}] exceeds component blob count ({})",
                comp_start,
                comp_start + comp_count,
                comp_blobs.len()
            )));
        }

        let mut components = toml::Table::new();
        for &(tn_off, tn_len, d_off, d_len) in comp_blobs.iter().skip(comp_start).take(comp_count) {
            let type_name = read_string(string_table, tn_off, tn_len)?;
            let comp_data_str = read_string(string_table, d_off, d_len)?;
            let comp_value: toml::Value = toml::from_str(&comp_data_str)
                .map_err(|e| NodeError::BinaryDe(format!("component TOML: {}", e)))?;
            components.insert(type_name, comp_value);
        }

        nodes.push(NodeData {
            id: uuid,
            name,
            order,
            parent,
            transform_3d,
            transform_2d: None,
            components,
            scripts,
            instance,
            overrides,
        });
    }

    Ok(NodeFile {
        header: node_header,
        nodes,
    })
}

fn read_string(string_table: &[u8], offset: usize, len: usize) -> Result<String, NodeError> {
    if offset + len > string_table.len() {
        return Err(NodeError::BinaryDe(
            "string table offset out of bounds".into(),
        ));
    }
    // The string table stores null-terminated strings; the len includes the content
    // but we stored the content length (without null terminator).
    let bytes = &string_table[offset..offset + len];
    String::from_utf8(bytes.to_vec()).map_err(|e| NodeError::BinaryDe(e.to_string()))
}

/// Helper to build a string table with null-terminated entries.
struct StringTableBuilder {
    data: Vec<u8>,
}

#[derive(Debug, Clone, Copy)]
struct StringEntry {
    offset: usize,
    len: usize,
}

impl StringTableBuilder {
    fn new() -> Self {
        Self { data: Vec::new() }
    }

    fn add(&mut self, s: &str) -> StringEntry {
        let offset = self.data.len();
        let len = s.len();
        self.data.extend_from_slice(s.as_bytes());
        self.data.push(0); // null terminator
        StringEntry { offset, len }
    }
}

// ===========================================================================
// Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file::NodeSettings;

    fn make_test_tree() -> NodeFile {
        let node_file_id = Uuid::parse_str("aaaaaaaa-0000-0000-0000-000000000001").unwrap();
        let root_id = Uuid::parse_str("bbbbbbbb-0000-0000-0000-000000000001").unwrap();
        let child_id = Uuid::parse_str("cccccccc-0000-0000-0000-000000000002").unwrap();

        let mut components = toml::Table::new();
        let mut speed = toml::Table::new();
        speed.insert("value".to_string(), toml::Value::Float(5.0));
        components.insert("Speed".to_string(), toml::Value::Table(speed));

        NodeFile {
            header: NodeHeader {
                id: node_file_id,
                name: "TestTree".to_string(),
                format_version: 1,
                settings: NodeSettings::default(),
            },
            nodes: vec![
                NodeData {
                    id: root_id,
                    name: "Root".to_string(),
                    order: 0,
                    parent: None,
                    transform_3d: Transform3DData {
                        position: [1.0, 2.0, 3.0],
                        rotation: [0.0, 0.0, 0.0, 1.0],
                        scale: [1.0, 1.0, 1.0],
                    },
                    transform_2d: None,
                    components: components.clone(),
                    scripts: toml::Table::new(),
                    instance: None,
                    overrides: None,
                },
                NodeData {
                    id: child_id,
                    name: "Child".to_string(),
                    order: 10,
                    parent: Some(root_id),
                    transform_3d: Transform3DData::default(),
                    transform_2d: None,
                    components: toml::Table::new(),
                    scripts: toml::Table::new(),
                    instance: None,
                    overrides: None,
                },
            ],
        }
    }

    #[test]
    fn write_read_round_trip() {
        let tree = make_test_tree();
        let data = write_binary(&tree).unwrap();
        let restored = read_binary(&data).unwrap();
        assert_eq!(tree, restored);
    }

    #[test]
    fn binary_header_magic_and_version() {
        let tree = make_test_tree();
        let data = write_binary(&tree).unwrap();
        assert_eq!(&data[0..4], b"ACND");
        let version = u32::from_le_bytes(data[4..8].try_into().unwrap());
        assert_eq!(version, 1);
    }

    #[test]
    fn binary_node_count_matches() {
        let tree = make_test_tree();
        let data = write_binary(&tree).unwrap();
        let node_count = u32::from_le_bytes(data[8..12].try_into().unwrap());
        assert_eq!(node_count, 2);
    }

    #[test]
    fn empty_node_round_trip() {
        let tree = NodeFile {
            header: NodeHeader {
                id: Uuid::parse_str("11111111-0000-0000-0000-000000000000").unwrap(),
                name: "Empty".to_string(),
                format_version: 1,
                settings: NodeSettings::default(),
            },
            nodes: vec![],
        };
        let data = write_binary(&tree).unwrap();
        let restored = read_binary(&data).unwrap();
        assert_eq!(tree, restored);
    }

    #[test]
    fn node_with_instance_and_overrides_round_trip() {
        let root_id = Uuid::parse_str("dddddddd-0000-0000-0000-000000000001").unwrap();
        let mut overrides = toml::Table::new();
        overrides.insert("color".to_string(), toml::Value::String("red".to_string()));

        let tree = NodeFile {
            header: NodeHeader {
                id: Uuid::parse_str("dddddddd-0000-0000-0000-000000000000").unwrap(),
                name: "InstanceTree".to_string(),
                format_version: 1,
                settings: NodeSettings::default(),
            },
            nodes: vec![NodeData {
                id: root_id,
                name: "PrefabRoot".to_string(),
                order: 0,
                parent: None,
                transform_3d: Transform3DData::default(),
                transform_2d: None,
                components: toml::Table::new(),
                scripts: toml::Table::new(),
                instance: Some("prefabs/enemy.acacia".to_string()),
                overrides: Some(overrides),
            }],
        };

        let data = write_binary(&tree).unwrap();
        let restored = read_binary(&data).unwrap();
        assert_eq!(tree, restored);
    }

    #[test]
    fn node_with_scripts_round_trip() {
        let root_id = Uuid::parse_str("eeeeeeee-0000-0000-0000-000000000001").unwrap();
        let mut scripts = toml::Table::new();
        let mut enemy_ai = toml::Table::new();
        enemy_ai.insert("speed".to_string(), toml::Value::Float(3.0));
        enemy_ai.insert("aggro_range".to_string(), toml::Value::Float(10.0));
        scripts.insert("EnemyAI".to_string(), toml::Value::Table(enemy_ai));

        let tree = NodeFile {
            header: NodeHeader {
                id: Uuid::parse_str("eeeeeeee-0000-0000-0000-000000000000").unwrap(),
                name: "ScriptTree".to_string(),
                format_version: 1,
                settings: NodeSettings::default(),
            },
            nodes: vec![NodeData {
                id: root_id,
                name: "ScriptedNode".to_string(),
                order: 0,
                parent: None,
                transform_3d: Transform3DData::default(),
                transform_2d: None,
                components: toml::Table::new(),
                scripts,
                instance: None,
                overrides: None,
            }],
        };

        let data = write_binary(&tree).unwrap();
        let restored = read_binary(&data).unwrap();
        assert_eq!(tree, restored);
    }

    #[test]
    fn invalid_magic_rejected() {
        let mut data = write_binary(&make_test_tree()).unwrap();
        data[0] = b'X';
        assert!(read_binary(&data).is_err());
    }

    #[test]
    fn truncated_data_rejected() {
        let data = vec![0u8; 10]; // way too small
        assert!(read_binary(&data).is_err());
    }
}
