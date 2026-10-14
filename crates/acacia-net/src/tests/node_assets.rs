use acacia_core::{Asset, AssetId};
use acacia_ecs::World;
use acacia_loader::{
    AssetLoader, AssetServer, Catalog, CatalogEntry, GroupDescriptor, GroupId, Handle, LoadContext,
};
use acacia_node::{NodeAsset, NodeData, NodeFile, NodeHeader};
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
    NodeData {
        id,
        parent,
        name: if parent.is_none() { "Root" } else { "Child" }.into(),
        order: 0,
        dimension: Some("general".into()),
        #[cfg(feature = "dimension-2d")]
        transform_2d: None,
        #[cfg(feature = "dimension-3d")]
        transform_3d: None,
        components: Default::default(),
        scripts: Default::default(),
        refs: Default::default(),
        instance: None,
        overrides: None,
    }
}

pub fn install(world: &mut World, file: NodeFile, waiting: bool) -> (AssetId, Handle<NodeAsset>) {
    struct Loader {
        file: NodeFile,
        dependency: Option<AssetId>,
    }
    impl AssetLoader for Loader {
        type Asset = NodeAsset;
        fn load(
            &self,
            _: &[u8],
            context: &mut LoadContext,
        ) -> Result<NodeAsset, acacia_loader::AssetError> {
            if let Some(id) = self.dependency.filter(|id| *id != context.asset_id) {
                context.add_dependency(id);
            }
            Ok(NodeAsset(self.file.clone()))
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
        assert_eq!(dependency.state(), acacia_loader::HandleState::Loaded);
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
