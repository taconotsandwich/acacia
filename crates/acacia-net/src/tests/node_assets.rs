use acacia_binary::Value;
use acacia_core::{Asset, AssetId};
use acacia_ecs::World;
use acacia_loader::{AssetLoader, AssetServer, Catalog, CatalogEntry, GroupDescriptor, GroupId, Handle, LoadContext};
use acacia_node::{NodeAsset, NodeComponent, NodeData, NodeFile, NodeHeader, NodeRole};
use uuid::Uuid;

pub fn file() -> NodeFile {
    let root = Uuid::new_v4();
    NodeFile {
        header: NodeHeader {
            id: Uuid::new_v4(),
            name: "Actor".into(),
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: Default::default(),
        },
        nodes: vec![node(root, None), node(Uuid::new_v4(), Some(root))],
    }
}

fn node(id: Uuid, parent: Option<Uuid>) -> NodeData {
    let name = if parent.is_none() { "Root" } else { "Child" };
    NodeData {
        parent,
        ..NodeData::general(id, name)
    }
}

/// Puts `node` and the nodes below it in one role: "client" or "server".
pub fn limit(node: &mut NodeData, role: &str) {
    let fields = [("role", Value::String(role.into()))];
    let (key, payload) = acacia_node::stable_component_payload(NodeRole::DESCRIPTOR_KEY, &fields).unwrap();
    node.components.insert(key, payload);
}

/// The component that a node in one role has in a world.
pub fn role(name: &str) -> NodeRole {
    let fields = [("role".to_owned(), Value::String(name.into()))];
    NodeRole::decode_component(&Value::Table(fields.into())).unwrap()
}

pub fn install(world: &mut World, file: NodeFile, waiting: bool) -> (AssetId, Handle<NodeAsset>) {
    struct Loader {
        file: NodeFile,
        dependency: Option<AssetId>,
    }
    impl AssetLoader for Loader {
        type Asset = NodeAsset;
        fn load(&self, _: &[u8], context: &mut LoadContext) -> Result<NodeAsset, acacia_loader::AssetError> {
            if let Some(id) = self.dependency.filter(|id| *id != context.asset_id) {
                context.add_dependency(id);
            }
            Ok(acacia_node::engine::node_asset(self.file.clone()))
        }
        fn extensions(&self) -> &[&str] {
            &["acacia"]
        }
    }
    let asset = AssetId::new();
    let dependency = waiting.then(AssetId::new);
    let mut server = AssetServer::new();
    server.register_loader(Loader { file, dependency });
    let entries = std::iter::once(asset)
        .chain(dependency)
        .map(|id| CatalogEntry {
            asset_id: id,
            type_name: NodeAsset::TYPE_NAME.into(),
            content_group: GroupId(1),
            offset: 0,
            compressed_size: 0,
            uncompressed_size: 0,
            dependencies: vec![],
            keys: vec![format!("project://{id}")],
            labels: vec![],
        })
        .collect();
    server.add_catalog(FixtureCatalog(entries));
    if let Some(id) = dependency {
        let dependency = server.load_from_bytes::<NodeAsset>(id, &[]);
        assert_eq!(dependency.state(), acacia_core::AssetState::Loaded);
    }
    let handle = server.load_from_bytes::<NodeAsset>(asset, &[]);
    acacia_node::ensure_node_runtime(world);
    world.insert_resource(server);
    (asset, handle)
}

struct FixtureCatalog(Vec<CatalogEntry>);
impl Catalog for FixtureCatalog {
    fn resolve_id(&self, id: AssetId) -> Option<&CatalogEntry> {
        self.0.iter().find(|entry| entry.asset_id == id)
    }
    fn resolve_key(&self, _: &str) -> Option<&CatalogEntry> {
        None
    }
    fn resolve_label(&self, _: &str) -> Vec<&CatalogEntry> {
        vec![]
    }
    fn group_descriptor(&self, _: GroupId) -> Option<&GroupDescriptor> {
        None
    }
    fn all_entries(&self) -> &[CatalogEntry] {
        &self.0
    }
}
