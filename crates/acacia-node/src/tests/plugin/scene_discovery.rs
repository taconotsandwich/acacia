use super::*;

struct DiscoveryCalls {
    calls: core::sync::atomic::AtomicUsize,
    root: AssetId,
}
impl Resource for DiscoveryCalls {}

struct CatalogLookups(Arc<core::sync::atomic::AtomicUsize>);

impl acacia_loader::Catalog for CatalogLookups {
    fn resolve_id(&self, _id: AssetId) -> Option<&CatalogEntry> {
        self.0.fetch_add(1, Ordering::SeqCst);
        None
    }
    fn resolve_key(&self, _key: &str) -> Option<&CatalogEntry> {
        None
    }
    fn resolve_label(&self, _label: &str) -> Vec<&CatalogEntry> {
        Vec::new()
    }
    fn group_descriptor(&self, _id: acacia_loader::GroupId) -> Option<&GroupDescriptor> {
        None
    }
    fn all_entries(&self) -> &[CatalogEntry] {
        &[]
    }
}

fn counted_scene_references(
    world: &acacia_ecs::World,
    _file: &NodeFile,
    _registry: &NodeComponentRegistry,
    _ids: &[AssetId],
) -> Vec<String> {
    let calls = world.resource::<DiscoveryCalls>();
    calls.calls.fetch_add(1, Ordering::SeqCst);
    if world
        .resource::<AssetServer>()
        .get_untyped_handle(calls.root)
        .is_some_and(|handle| handle.state() == AssetState::Loaded)
    {
        vec!["project://assets/collector-missing.scene-data".into()]
    } else {
        Vec::new()
    }
}

#[test]
fn unchanged_pending_assets_do_not_repeat_scene_reference_collection() {
    let (root, child) = (AssetId::new(), AssetId::new());
    let gate = Arc::new(FetchGate::default());
    let mut app = app_with_gate(root, child, false, Some(gate.clone()));
    let _release_on_failure = ReleaseFetch(gate.clone());
    let lookups = Arc::new(core::sync::atomic::AtomicUsize::new(0));
    app.world
        .resource_mut::<AssetServer>()
        .add_catalog(CatalogLookups(lookups.clone()));
    app.world.insert_resource(DiscoveryCalls {
        calls: core::sync::atomic::AtomicUsize::new(0),
        root,
    });
    crate::plugin::SceneAssetReferences::register(&mut app.world, counted_scene_references);
    let file = scene(&app, root);
    let registry = app.world.remove_resource::<NodeComponentRegistry>().unwrap();
    let mut assets = crate::plugin::readiness::SceneAssets::new(&app.world, &registry, &file).unwrap();
    let deadline = std::time::Instant::now() + core::time::Duration::from_secs(5);
    while !gate.started.load(Ordering::SeqCst) {
        assert!(std::time::Instant::now() < deadline, "fixture fetch did not start");
        assert!(!assets.poll(&mut app.world, &registry));
        std::thread::yield_now();
    }
    assert!(!assets.poll(&mut app.world, &registry));
    let before = (
        app.world.resource::<DiscoveryCalls>().calls.load(Ordering::SeqCst),
        lookups.load(Ordering::SeqCst),
    );
    for _ in 0..20 {
        assert!(!assets.poll(&mut app.world, &registry));
    }
    assert_eq!(
        (
            app.world.resource::<DiscoveryCalls>().calls.load(Ordering::SeqCst) - before.0,
            lookups.load(Ordering::SeqCst) - before.1,
        ),
        (0, 0),
        "unchanged dependency state must reuse the collected references"
    );
}

#[test]
fn newly_loaded_assets_are_collected_before_scene_activation() {
    let (root, child) = (AssetId::new(), AssetId::new());
    let mut app = app(root, child, false);
    app.world.insert_resource(DiscoveryCalls {
        calls: core::sync::atomic::AtomicUsize::new(0),
        root,
    });
    crate::plugin::SceneAssetReferences::register(&mut app.world, counted_scene_references);
    let file = scene(&app, root);
    load_node_file_into_world(&mut app.world, &file).unwrap();
    assert!(crate::plugin::SceneAssetReferences::was_reported(
        &app.world,
        "project://assets/collector-missing.scene-data"
    ));
}

#[test]
fn a_resident_scene_closure_settles_in_one_poll() {
    let (root, child) = (AssetId::new(), AssetId::new());
    let mut app = app(root, child, false);
    let file = scene(&app, root);
    load_node_file_into_world(&mut app.world, &file).unwrap();
    let registry = app.world.remove_resource::<NodeComponentRegistry>().unwrap();
    let mut assets = crate::plugin::readiness::SceneAssets::new(&app.world, &registry, &file).unwrap();
    assert!(
        assets.poll(&mut app.world, &registry),
        "a resident closure must converge without yielding to a polling sleep"
    );
}

fn child_key_reference(
    _world: &acacia_ecs::World,
    _file: &NodeFile,
    _registry: &NodeComponentRegistry,
    _ids: &[AssetId],
) -> Vec<String> {
    vec!["project://assets/child.scene-data".into()]
}

#[test]
fn a_resident_closure_reached_by_key_and_by_id_settles_in_one_poll() {
    // The collector names the child by key before the root's dependencies name
    // it by id: the second reference reaches an asset discovery already
    // tracks, so that pass changes nothing the next one could wait on.
    let (root, child) = (AssetId::new(), AssetId::new());
    let mut app = app(root, child, false);
    let file = scene(&app, root);
    load_node_file_into_world(&mut app.world, &file).unwrap();
    crate::plugin::SceneAssetReferences::register(&mut app.world, child_key_reference);
    let registry = app.world.remove_resource::<NodeComponentRegistry>().unwrap();
    let mut assets = crate::plugin::readiness::SceneAssets::new(&app.world, &registry, &file).unwrap();
    assert!(
        assets.poll(&mut app.world, &registry),
        "a resident closure must converge without yielding to a polling sleep"
    );
}

struct ReferenceMetadata(Option<String>);
impl Resource for ReferenceMetadata {}
impl Asset for ReferenceMetadata {
    const TYPE_NAME: &'static str = "test.readiness-metadata";
}

struct MetadataLoader;
impl AssetLoader for MetadataLoader {
    type Asset = ReferenceMetadata;
    fn load(&self, _bytes: &[u8], _ctx: &mut LoadContext) -> Result<ReferenceMetadata, acacia_loader::AssetError> {
        Ok(ReferenceMetadata(None))
    }
    fn extensions(&self) -> &[&str] {
        &["readiness-metadata"]
    }
}

struct RepublishingMetadata {
    handle: acacia_loader::Handle<ReferenceMetadata>,
    child: AssetId,
    published: AtomicBool,
}
impl Resource for RepublishingMetadata {}

fn republished_references(
    world: &acacia_ecs::World,
    _file: &NodeFile,
    _registry: &NodeComponentRegistry,
    ids: &[AssetId],
) -> Vec<String> {
    let metadata = world.resource::<RepublishingMetadata>();
    let snapshot = metadata.handle.get().unwrap();
    let mut references = vec![metadata.handle.id().to_string()];
    if let Some(reference) = &snapshot.0 {
        references.push(reference.clone());
    }
    if ids.contains(&metadata.child) && !metadata.published.swap(true, Ordering::SeqCst) {
        // Publish a new loaded value after this pass took its snapshot, as an
        // asset reload completing during collection can do.
        assert!(acacia_loader::engine::handle_reload_with(
            &metadata.handle,
            ReferenceMetadata(Some("project://assets/republished-missing.scene-data".into()))
        ));
        assert_eq!(metadata.handle.state(), AssetState::Loaded);
    }
    references
}

#[test]
fn republished_loaded_metadata_is_reconfirmed_before_activation() {
    let (root, child) = (AssetId::new(), AssetId::new());
    let mut app = app(root, child, false);
    let file = scene(&app, root);
    load_node_file_into_world(&mut app.world, &file).unwrap();
    let handle = {
        let mut server = app.world.resource_mut::<AssetServer>();
        server.register_loader(MetadataLoader);
        server.load_from_bytes::<ReferenceMetadata>(AssetId::new(), b"")
    };
    assert_eq!(handle.state(), AssetState::Loaded);
    app.world.insert_resource(RepublishingMetadata {
        handle,
        child,
        published: AtomicBool::new(false),
    });
    crate::plugin::SceneAssetReferences::register(&mut app.world, republished_references);
    let registry = app.world.remove_resource::<NodeComponentRegistry>().unwrap();
    crate::plugin::readiness::SceneAssets::new(&app.world, &registry, &file)
        .unwrap()
        .wait(&mut app.world, &registry);
    assert!(crate::plugin::SceneAssetReferences::was_reported(
        &app.world,
        "project://assets/republished-missing.scene-data"
    ));
}

struct ChannelWake(std::sync::mpsc::Sender<()>);

impl alloc::task::Wake for ChannelWake {
    fn wake(self: Arc<Self>) {
        let _ = self.0.send(());
    }
}

#[test]
fn asset_state_change_recollects_while_another_asset_remains_loading() {
    let (root, blocked) = (AssetId::new(), AssetId::new());
    let root_gate = Arc::new(FetchGate::default());
    let blocked_gate = Arc::new(FetchGate::default());
    let mut app = app_with_entries(&[
        (root, "root", b"leaf".to_vec(), Some(root_gate.clone())),
        (blocked, "blocked", b"leaf".to_vec(), Some(blocked_gate.clone())),
    ]);
    let _release_root = ReleaseFetch(root_gate.clone());
    let _release_blocked = ReleaseFetch(blocked_gate.clone());
    app.world.insert_resource(DiscoveryCalls {
        calls: core::sync::atomic::AtomicUsize::new(0),
        root,
    });
    crate::plugin::SceneAssetReferences::register(&mut app.world, counted_scene_references);

    let file = scene_for_assets(&app, &[root, blocked]);
    let registry = app.world.remove_resource::<NodeComponentRegistry>().unwrap();
    let mut assets = crate::plugin::readiness::SceneAssets::new(&app.world, &registry, &file).unwrap();
    assert!(!assets.poll(&mut app.world, &registry));
    root_gate.wait_started();
    blocked_gate.wait_started();

    let (tx, rx) = std::sync::mpsc::channel();
    let handle = app
        .world
        .resource::<AssetServer>()
        .get_handle::<SceneData>(root)
        .expect("root handle must exist");
    acacia_loader::engine::handle_add_waker(&handle, core::task::Waker::from(Arc::new(ChannelWake(tx))));
    root_gate.release();
    rx.recv().unwrap();
    assert_eq!(handle.state(), AssetState::Loaded);

    assert!(!assets.poll(&mut app.world, &registry));
    assert!(
        crate::plugin::SceneAssetReferences::was_reported(&app.world, "project://assets/collector-missing.scene-data"),
        "root transitioning to Loaded must trigger recollection even while another asset stays Loading"
    );
}

/// A packed node asset whose one node carries `component`, which no registry
/// describes.
fn node_asset_bytes(component: &str) -> Vec<u8> {
    let source = format!(
        "[node_file]\nid = \"{}\"\nname = \"Asset\"\nformat_version = {NODE_FORMAT}\n\
         [[node]]\nid = \"{}\"\nname = \"Root\"\ndimension = \"general\"\n\
         [node.components.\"{component}\"]\nsource = \"menu.html\"\n",
        uuid::Uuid::new_v4(),
        uuid::Uuid::new_v4()
    );
    crate::binary::write::write_binary(&crate::parse_node_file(&source).unwrap()).unwrap()
}

#[test]
fn a_ui_document_a_scene_uses_is_not_read_as_a_scene() {
    let [uses_menu, uses_prefab, menu, prefab] = core::array::from_fn(|_| AssetId::new());
    let mut app = app_with_entries(&[
        (uses_menu, "uses-menu", format!("depends:{menu}").into_bytes(), None),
        (
            uses_prefab,
            "uses-prefab",
            format!("depends:{prefab}").into_bytes(),
            None,
        ),
    ]);
    let handles = [(menu, crate::UI_DOCUMENT_COMPONENT), (prefab, "test.readiness.Unknown")].map(|(id, component)| {
        app.world
            .resource::<AssetServer>()
            .load_from_bytes::<crate::NodeAsset>(id, &node_asset_bytes(component))
    });
    for handle in &handles {
        assert_eq!(handle.state(), AssetState::Loaded);
    }

    let messages = capture_messages(|| {
        let file = scene_for_assets(&app, &[uses_menu, uses_prefab]);
        load_node_file_into_world(&mut app.world, &file).unwrap();
    });
    let unread: Vec<_> = messages
        .iter()
        .filter(|line| line.contains("references cannot be read"))
        .collect();
    assert_eq!(unread.len(), 1, "{messages:?}");
    assert!(unread[0].contains(&prefab.to_string()), "{messages:?}");
}

fn with_role(mut node: crate::NodeData, role: &str) -> crate::NodeData {
    let (key, payload) = crate::stable_component_payload(
        "acacia.core.NodeRole",
        &[("role", acacia_binary::Value::String(role.into()))],
    )
    .unwrap();
    node.components.insert(key, payload);
    node
}

/// Two nodes that each refer to one of `assets`: the client's and the
/// server's.
fn scene_of_both_roles(app: &App, assets: [AssetId; 2]) -> NodeFile {
    let mut file = scene_for_assets(app, &assets);
    for (node, role) in file.nodes.iter_mut().zip(["client", "server"]) {
        *node = with_role(node.clone(), role);
    }
    file
}

/// `file` with its second node, the server's, under the client's first.
fn with_conflict(mut file: NodeFile) -> NodeFile {
    file.nodes[1].parent = Some(file.nodes[0].id);
    file
}

fn play_as(app: &mut App, policy: crate::NodeLoadPolicy) {
    app.world.insert_resource(policy);
}

/// The state of `asset`, or `None` when nothing asked for it.
fn requested(app: &App, asset: AssetId) -> Option<AssetState> {
    app.world
        .resource::<AssetServer>()
        .get_untyped_handle(asset)
        .map(|handle| handle.state())
}

fn app_with_two_assets() -> (App, [AssetId; 2]) {
    let assets = [AssetId::new(), AssetId::new()];
    let app = app_with_entries(&[
        (assets[0], "of-client", b"leaf".to_vec(), None),
        (assets[1], "of-server", b"leaf".to_vec(), None),
    ]);
    (app, assets)
}

#[test]
fn a_scene_waits_only_for_the_assets_of_the_nodes_its_role_loads() {
    let (mut app, assets) = app_with_two_assets();
    play_as(&mut app, crate::NodeLoadPolicy::for_client([]));
    let file = scene_of_both_roles(&app, assets);

    let loaded = load_node_file_into_world(&mut app.world, &file).unwrap();

    assert_eq!(loaded.all_entities.len(), 1);
    assert!(app.world.lookup_by_id(file.nodes[0].id).is_some());
    assert_eq!(requested(&app, assets[0]), Some(AssetState::Loaded));
    assert_eq!(requested(&app, assets[1]), None);
}

#[test]
fn a_scene_with_a_conflict_of_roles_does_not_load() {
    let (mut app, assets) = app_with_two_assets();
    play_as(&mut app, crate::NodeLoadPolicy::for_client([]));
    let file = with_conflict(scene_of_both_roles(&app, assets));

    let error = load_node_file_into_world(&mut app.world, &file).unwrap_err();

    assert!(matches!(error, crate::NodeError::InvalidNodeRole(_)), "{error:?}");
    assert_eq!(assets.map(|asset| requested(&app, asset)), [None, None]);
}

#[test]
fn an_asynchronous_load_follows_the_role() {
    let (mut app, assets) = app_with_two_assets();
    play_as(&mut app, crate::NodeLoadPolicy::for_server([]));
    let file = scene_of_both_roles(&app, assets);
    let path = SceneFile::write("role-scene", &file);

    let op = load_node_async(&mut app.world, path.path());
    let deadline = std::time::Instant::now() + core::time::Duration::from_secs(5);
    while !op.is_ready() && !op.has_failed() {
        assert!(std::time::Instant::now() < deadline);
        app.update();
    }
    assert!(op.allow_activation());
    app.update();

    assert!(op.is_complete());
    assert!(app.world.lookup_by_id(file.nodes[0].id).is_none());
    assert!(app.world.lookup_by_id(file.nodes[1].id).is_some());
    assert_eq!(requested(&app, assets[0]), None);
    assert_eq!(requested(&app, assets[1]), Some(AssetState::Loaded));
}

#[test]
fn an_asynchronous_load_with_a_conflict_of_roles_fails_and_says_why() {
    let (mut app, assets) = app_with_two_assets();
    play_as(&mut app, crate::NodeLoadPolicy::for_server([]));
    let file = with_conflict(scene_of_both_roles(&app, assets));
    let path = SceneFile::write("role-conflict", &file);

    let messages = capture_messages(|| {
        assert!(load_node_async(&mut app.world, path.path()).has_failed());
    });

    let conflict = "node 'Reference1' is only in the server, but node 'Reference0' above it is only in the client";
    let line = format!("node file '{}' cannot be loaded: {conflict}", path.path());
    assert!(
        messages.iter().any(|message| message.starts_with(&line)),
        "{messages:?}"
    );
}

#[test]
fn a_node_asset_with_a_conflict_of_roles_is_reported_and_adds_no_references() {
    let [uses_conflict, uses_valid, conflicting, valid, of_conflict, of_valid] =
        core::array::from_fn(|_| AssetId::new());
    let mut app = app_with_entries(&[
        (
            uses_conflict,
            "uses-conflict",
            format!("depends:{conflicting}").into_bytes(),
            None,
        ),
        (uses_valid, "uses-valid", format!("depends:{valid}").into_bytes(), None),
        (of_conflict, "of-conflict", b"leaf".to_vec(), None),
        (of_valid, "of-valid", b"leaf".to_vec(), None),
    ]);
    let files = [
        (conflicting, with_conflict(scene_of_both_roles(&app, [of_conflict; 2]))),
        (valid, scene_for_assets(&app, &[of_valid])),
    ];
    let _handles = files.map(|(id, file)| {
        let bytes = crate::binary::write::write_binary(&file).unwrap();
        let server = app.world.resource::<AssetServer>();
        let handle = server.load_from_bytes::<crate::NodeAsset>(id, &bytes);
        assert_eq!(handle.state(), AssetState::Loaded);
        handle
    });
    play_as(&mut app, crate::NodeLoadPolicy::for_client([]));

    let messages = capture_messages(|| {
        let file = scene_for_assets(&app, &[uses_conflict, uses_valid]);
        load_node_file_into_world(&mut app.world, &file).unwrap();
    });

    let line = format!("node asset '{conflicting}' cannot be used: node 'Reference1' is only in the server");
    assert_eq!(
        messages.iter().filter(|message| message.starts_with(&line)).count(),
        1,
        "{messages:?}"
    );
    assert_eq!(requested(&app, of_conflict), None);
    assert_eq!(requested(&app, of_valid), Some(AssetState::Loaded));
}
