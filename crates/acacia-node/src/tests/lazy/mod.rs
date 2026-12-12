use super::*;

fn test_toml(version: u32) -> String {
    format!(
        r#"
[node_file]
id = "f1a2b3c4-0000-0000-0000-000000000001"
name = "Test Level"
format_version = {version}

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
"#
    )
}

#[test]
fn skeleton_parse_extracts_all_nodes() {
    let tree = LazyNodeFile::open(&test_toml(crate::NODE_FILE_FORMAT)).unwrap();
    assert_eq!(tree.node_count(), 3);
    assert_eq!(tree.skeletons[0].name, "player");
    assert_eq!(tree.skeletons[1].name, "camera");
    assert_eq!(tree.skeletons[2].name, "light");
}

#[test]
fn skeleton_parse_extracts_hierarchy() {
    let tree = LazyNodeFile::open(&test_toml(crate::NODE_FILE_FORMAT)).unwrap();
    let player_id: Uuid = "a7f3b2c1-0000-0000-0000-000000000001".parse().unwrap();

    assert!(tree.skeletons[0].parent.is_none());
    assert_eq!(tree.skeletons[1].parent, Some(player_id));
    assert_eq!(tree.skeletons[2].parent, Some(player_id));
}

#[test]
fn header_parsed_correctly() {
    let tree = LazyNodeFile::open(&test_toml(crate::NODE_FILE_FORMAT)).unwrap();
    assert_eq!(tree.node_name(), "Test Level");
}

#[cfg(feature = "dimension-3d")]
#[test]
fn on_demand_parse_returns_full_node() {
    let mut tree = LazyNodeFile::open(&test_toml(crate::NODE_FILE_FORMAT)).unwrap();
    let camera_id: Uuid = "b2c3d4e5-0000-0000-0000-000000000002".parse().unwrap();

    let node = tree.get_node(camera_id).unwrap();
    assert_eq!(&*node.name, "camera");
    assert_eq!(node.transform_3d.as_ref().unwrap().position, [0.0, 2.0, -5.0]);
    assert!(node.components.contains_key("22222222-0000-0000-0000-000000000001"));
}

#[cfg(feature = "dimension-3d")]
#[test]
fn on_demand_parse_caches_result() {
    let mut tree = LazyNodeFile::open(&test_toml(crate::NODE_FILE_FORMAT)).unwrap();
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
    let mut tree = LazyNodeFile::open(&test_toml(crate::NODE_FILE_FORMAT)).unwrap();
    let fake_id: Uuid = "00000000-0000-0000-0000-000000000099".parse().unwrap();
    assert!(tree.get_node(fake_id).is_err());
}

#[test]
fn open_rejects_unsupported_node_format() {
    let unsupported = crate::NODE_FILE_FORMAT + 1;
    assert!(matches!(
        LazyNodeFile::open(&test_toml(unsupported)),
        Err(NodeError::UnknownFormatVersion(value)) if value == unsupported
    ));
}
