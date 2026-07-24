use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};

use uuid::Uuid;

use crate::error::NodeError;
use crate::file::{NodeData, NodeHeader};

/// Skeleton info for a node -- enough to build the hierarchy without
/// parsing component data.
#[derive(Debug, Clone)]
pub struct NodeSkeleton {
    pub id: Uuid,
    pub name: String,
    pub parent: Option<Uuid>,
    pub order: i32,
}

/// Byte range within the TOML source for a single `[[node]]` entry.
#[derive(Debug, Clone, Copy)]
struct ByteRange {
    start: usize,
    end: usize,
}

/// A node file that only parses skeleton data on open, deferring full node
/// parsing until individual nodes are requested. Suitable for editor use with
/// large node files (thousands of nodes).
///
/// `load_node` remains available for eager loading. `LazyNodeFile::open()` is
/// the lazy path.
pub struct LazyNodeFile {
    /// The raw TOML source, kept in memory for on-demand parsing.
    source: String,
    /// Parsed header from the `[node_file]` section.
    pub header: NodeHeader,
    /// Skeleton data for every node, in file order.
    pub skeletons: Vec<NodeSkeleton>,
    /// UUID -> byte range index for seeking into the source.
    byte_index: HashMap<Uuid, ByteRange>,
    /// LRU cache of fully-parsed nodes.
    cache: LruCache<Uuid, NodeData>,
    /// Path the file was opened from, if any.
    path: Option<PathBuf>,
}

/// A simple fixed-capacity LRU cache.
struct LruCache<K: Eq + std::hash::Hash + Clone, V> {
    capacity: usize,
    entries: HashMap<K, V>,
    order: VecDeque<K>,
}

impl<K: Eq + std::hash::Hash + Clone, V> LruCache<K, V> {
    fn new(capacity: usize) -> Self {
        Self {
            capacity,
            entries: HashMap::with_capacity(capacity),
            order: VecDeque::with_capacity(capacity),
        }
    }

    fn get(&mut self, key: &K) -> Option<&V> {
        if self.entries.contains_key(key) {
            self.touch(key);
            self.entries.get(key)
        } else {
            None
        }
    }

    fn insert(&mut self, key: K, value: V) {
        if self.entries.contains_key(&key) {
            self.entries.insert(key.clone(), value);
            self.touch(&key);
            return;
        }
        if self.entries.len() >= self.capacity {
            if let Some(evicted) = self.order.pop_front() {
                self.entries.remove(&evicted);
            }
        }
        self.order.push_back(key.clone());
        self.entries.insert(key, value);
    }

    fn len(&self) -> usize {
        self.entries.len()
    }

    fn touch(&mut self, key: &K) {
        if let Some(pos) = self.order.iter().position(|k| k == key) {
            self.order.remove(pos);
        }
        self.order.push_back(key.clone());
    }
}

/// Default LRU cache capacity for parsed nodes.
const DEFAULT_CACHE_CAPACITY: usize = 256;

impl LazyNodeFile {
    /// Open a node file from a TOML string, performing only a skeleton parse.
    ///
    /// This reads `id`, `name`, `parent`, and `order` from each `[[node]]`
    /// entry while recording byte offsets for later on-demand parsing.
    pub fn open(toml_str: &str) -> Result<Self, NodeError> {
        Self::open_inner(toml_str.to_owned(), None)
    }

    /// Open a node file from a file path.
    pub fn open_file(path: &Path) -> Result<Self, NodeError> {
        let source = std::fs::read_to_string(path)?;
        Self::open_inner(source, Some(path.to_owned()))
    }

    fn open_inner(source: String, path: Option<PathBuf>) -> Result<Self, NodeError> {
        // Parse the header by extracting just the [node_file] section.
        // We parse the full document as a acacia_binary::Value to get the header,
        // then scan for [[node]] entries by byte offset.
        let doc: acacia_binary::Value = toml::from_str(&source)?;

        let node_file_table = doc
            .get("node_file")
            .ok_or_else(|| NodeError::TomlParse(toml::from_str::<NodeHeader>("").unwrap_err()))?;

        let header: NodeHeader = acacia_binary::from_value(node_file_table.clone())
            .map_err(|error| NodeError::ValueDeserialize(error.to_string()))?;
        crate::load::require_node_format(header.format_version)?;

        // Build byte-offset index and skeleton data by scanning for [[node]] markers.
        let (skeletons, byte_index) = build_skeleton_index(&source)?;

        Ok(Self {
            source,
            header,
            skeletons,
            byte_index,
            cache: LruCache::new(DEFAULT_CACHE_CAPACITY),
            path,
        })
    }

    /// Get the node file ID.
    pub fn node_id(&self) -> Uuid {
        self.header.id
    }

    /// Get the node file name.
    pub fn node_name(&self) -> &str {
        &self.header.name
    }

    /// Get the number of nodes in the file.
    pub fn node_count(&self) -> usize {
        self.skeletons.len()
    }

    /// Get skeleton info for all nodes (cheap -- already parsed).
    pub fn all_skeletons(&self) -> &[NodeSkeleton] {
        &self.skeletons
    }

    /// Get the fully-parsed NodeData for a given UUID, parsing on demand
    /// and caching the result.
    pub fn get_node(&mut self, id: Uuid) -> Result<&NodeData, NodeError> {
        // Check cache first (need to use contains_key to avoid borrow issues).
        if self.cache.get(&id).is_some() {
            return Ok(self.cache.get(&id).unwrap());
        }

        // Parse on demand from byte range.
        let range = self
            .byte_index
            .get(&id)
            .ok_or(NodeError::MissingParent(id))?;

        let slice = &self.source[range.start..range.end];
        let node = parse_single_node(slice)?;

        self.cache.insert(id, node);
        Ok(self.cache.get(&id).unwrap())
    }

    /// Get the file path this tree was opened from, if any.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Returns the number of nodes currently in the LRU cache.
    pub fn cached_count(&self) -> usize {
        self.cache.len()
    }
}

/// Scan the TOML source for `[[node]]` entries, building skeleton data and
/// a byte-offset index.
fn build_skeleton_index(
    source: &str,
) -> Result<(Vec<NodeSkeleton>, HashMap<Uuid, ByteRange>), NodeError> {
    let mut skeletons = Vec::new();
    let mut byte_index = HashMap::new();

    // Find all [[node]] block start positions by scanning for the marker.
    let node_starts: Vec<usize> = find_node_block_starts(source);

    for (i, &start) in node_starts.iter().enumerate() {
        let end = if i + 1 < node_starts.len() {
            node_starts[i + 1]
        } else {
            source.len()
        };

        let block = &source[start..end];

        // Extract skeleton fields by parsing just this block as a single node.
        let skeleton = parse_skeleton(block)?;

        byte_index.insert(skeleton.id, ByteRange { start, end });
        skeletons.push(skeleton);
    }

    Ok((skeletons, byte_index))
}

/// Find byte offsets of all `[[node]]` markers in the source.
fn find_node_block_starts(source: &str) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut search_from = 0;

    while let Some(pos) = source[search_from..].find("[[node]]") {
        let absolute = search_from + pos;
        // Verify it's at the start of a line (or start of file).
        let is_line_start = absolute == 0 || source.as_bytes()[absolute - 1] == b'\n';
        if is_line_start {
            starts.push(absolute);
        }
        search_from = absolute + 8; // skip past "[[node]]"
    }

    starts
}

/// Parse skeleton fields (id, name, parent, order) from a single [[node]] block.
/// This is a lightweight parse that avoids deserializing component data.
fn parse_skeleton(block: &str) -> Result<NodeSkeleton, NodeError> {
    // We wrap the block in a table so TOML can parse it.
    // The block starts with [[node]], which TOML interprets as an array of tables.
    // We parse the block as a document with a single [[node]] entry.
    let doc: acacia_binary::Value = toml::from_str(block).map_err(NodeError::TomlParse)?;

    let nodes = doc.get("node").and_then(|v| v.as_array()).ok_or_else(|| {
        NodeError::TomlParse(toml::from_str::<acacia_binary::Value>("[[missing]]").unwrap_err())
    })?;

    let node = nodes.first().ok_or_else(|| {
        NodeError::TomlParse(toml::from_str::<acacia_binary::Value>("[[missing]]").unwrap_err())
    })?;

    let id_str = node.get("id").and_then(|v| v.as_str()).ok_or_else(|| {
        NodeError::TomlParse(toml::from_str::<acacia_binary::Value>("[[missing]]").unwrap_err())
    })?;

    let id: Uuid = id_str.parse().map_err(|_| {
        NodeError::TomlParse(toml::from_str::<acacia_binary::Value>("[[missing]]").unwrap_err())
    })?;

    let name = node
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_owned();

    let parent = node
        .get("parent")
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<Uuid>().ok());

    let order = node.get("order").and_then(|v| v.as_integer()).unwrap_or(0) as i32;

    Ok(NodeSkeleton {
        id,
        name,
        parent,
        order,
    })
}

/// Parse a full NodeData from a single [[node]] block string.
fn parse_single_node(block: &str) -> Result<NodeData, NodeError> {
    // Parse the block as a document containing a single [[node]] array entry.
    let doc: acacia_binary::Value = toml::from_str(block).map_err(NodeError::TomlParse)?;

    let nodes = doc.get("node").and_then(|v| v.as_array()).ok_or_else(|| {
        NodeError::TomlParse(toml::from_str::<acacia_binary::Value>("[[missing]]").unwrap_err())
    })?;

    let node_value = nodes.first().ok_or_else(|| {
        NodeError::TomlParse(toml::from_str::<acacia_binary::Value>("[[missing]]").unwrap_err())
    })?;

    // Deserialize the node table into NodeData.
    let node: NodeData = acacia_binary::from_value(node_value.clone())
        .map_err(|error| NodeError::ValueDeserialize(error.to_string()))?;

    Ok(node)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_TOML: &str = r#"
[node_file]
id = "f1a2b3c4-0000-0000-0000-000000000001"
name = "Test Level"
format_version = 1

[[node]]
id = "a7f3b2c1-0000-0000-0000-000000000001"
name = "player"
order = 0

[node.transform_3d]
position = [0.0, 1.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components."11111111-0000-0000-0000-000000000001"]

[node.components."11111111-0000-0000-0000-000000000001".fields]
"11111111-0000-0000-0000-000000000101" = 100
"11111111-0000-0000-0000-000000000102" = 100

[[node]]
id = "b2c3d4e5-0000-0000-0000-000000000002"
name = "camera"
parent = "a7f3b2c1-0000-0000-0000-000000000001"
order = 0

[node.transform_3d]
position = [0.0, 2.0, -5.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components."22222222-0000-0000-0000-000000000001"]

[node.components."22222222-0000-0000-0000-000000000001".fields]
"22222222-0000-0000-0000-000000000101" = 60.0

[[node]]
id = "c3d4e5f6-0000-0000-0000-000000000003"
name = "light"
parent = "a7f3b2c1-0000-0000-0000-000000000001"
order = 1

[node.transform_3d]
position = [5.0, 10.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;

    #[test]
    fn skeleton_parse_extracts_all_nodes() {
        let tree = LazyNodeFile::open(TEST_TOML).unwrap();
        assert_eq!(tree.node_count(), 3);
        assert_eq!(tree.skeletons[0].name, "player");
        assert_eq!(tree.skeletons[1].name, "camera");
        assert_eq!(tree.skeletons[2].name, "light");
    }

    #[test]
    fn skeleton_parse_extracts_hierarchy() {
        let tree = LazyNodeFile::open(TEST_TOML).unwrap();
        let player_id: Uuid = "a7f3b2c1-0000-0000-0000-000000000001".parse().unwrap();

        assert!(tree.skeletons[0].parent.is_none());
        assert_eq!(tree.skeletons[1].parent, Some(player_id));
        assert_eq!(tree.skeletons[2].parent, Some(player_id));
    }

    #[test]
    fn header_parsed_correctly() {
        let tree = LazyNodeFile::open(TEST_TOML).unwrap();
        assert_eq!(tree.node_name(), "Test Level");
        assert_eq!(tree.header.format_version, 1);
    }

    #[cfg(feature = "dimension-3d")]
    #[test]
    fn on_demand_parse_returns_full_node() {
        let mut tree = LazyNodeFile::open(TEST_TOML).unwrap();
        let camera_id: Uuid = "b2c3d4e5-0000-0000-0000-000000000002".parse().unwrap();

        let node = tree.get_node(camera_id).unwrap();
        assert_eq!(node.name, "camera");
        assert_eq!(
            node.transform_3d.as_ref().unwrap().position,
            [0.0, 2.0, -5.0]
        );
        assert!(node
            .components
            .contains_key("22222222-0000-0000-0000-000000000001"));
    }

    #[cfg(feature = "dimension-3d")]
    #[test]
    fn on_demand_parse_caches_result() {
        let mut tree = LazyNodeFile::open(TEST_TOML).unwrap();
        let player_id: Uuid = "a7f3b2c1-0000-0000-0000-000000000001".parse().unwrap();

        assert_eq!(tree.cached_count(), 0);
        tree.get_node(player_id).unwrap();
        assert_eq!(tree.cached_count(), 1);
        tree.get_node(player_id).unwrap();
        assert_eq!(tree.cached_count(), 1);
    }

    #[test]
    fn lru_eviction_works() {
        let mut cache: LruCache<u32, String> = LruCache::new(3);
        cache.insert(1, "a".into());
        cache.insert(2, "b".into());
        cache.insert(3, "c".into());
        assert_eq!(cache.len(), 3);

        // Access 1 to make it recent.
        cache.get(&1);

        // Insert 4 -- should evict 2 (least recently used).
        cache.insert(4, "d".into());
        assert_eq!(cache.len(), 3);
        assert!(cache.get(&2).is_none());
        assert!(cache.get(&1).is_some());
        assert!(cache.get(&3).is_some());
        assert!(cache.get(&4).is_some());
    }

    #[test]
    fn missing_uuid_returns_error() {
        let mut tree = LazyNodeFile::open(TEST_TOML).unwrap();
        let fake_id: Uuid = "00000000-0000-0000-0000-000000000099".parse().unwrap();
        assert!(tree.get_node(fake_id).is_err());
    }

    #[test]
    fn open_rejects_unsupported_node_format() {
        let unsupported = TEST_TOML.replace(
            "format_version = 1",
            &format!("format_version = {}", u32::MAX),
        );
        assert!(matches!(
            LazyNodeFile::open(&unsupported),
            Err(NodeError::UnknownFormatVersion(value)) if value == u32::MAX
        ));
    }
}
