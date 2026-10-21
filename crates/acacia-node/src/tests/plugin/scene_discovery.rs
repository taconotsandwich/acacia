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
        .is_some_and(|handle| handle.state() == HandleState::Loaded)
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
    let registry = app
        .world
        .remove_resource::<NodeComponentRegistry>()
        .unwrap();
    let mut assets =
        crate::plugin::readiness::SceneAssets::new(&app.world, &registry, &file).unwrap();
    let deadline = std::time::Instant::now() + core::time::Duration::from_secs(5);
    while !gate.started.load(Ordering::SeqCst) {
        assert!(
            std::time::Instant::now() < deadline,
            "fixture fetch did not start"
        );
        assert!(!assets.poll(&mut app.world, &registry));
        std::thread::yield_now();
    }
    assert!(!assets.poll(&mut app.world, &registry));
    let before = (
        app.world
            .resource::<DiscoveryCalls>()
            .calls
            .load(Ordering::SeqCst),
        lookups.load(Ordering::SeqCst),
    );
    for _ in 0..20 {
        assert!(!assets.poll(&mut app.world, &registry));
    }
    assert_eq!(
        (
            app.world
                .resource::<DiscoveryCalls>()
                .calls
                .load(Ordering::SeqCst)
                - before.0,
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
