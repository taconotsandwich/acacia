use crate::NODE_FILE_FORMAT as NODE_FORMAT;

use crate::{
    NodeComponentDescriptor, NodeComponentRegistry, NodeFile, NodePlugin, canonicalize_node_components,
    load_node_async, load_node_file_into_world, load_node_file_into_world_with_sources,
};
use acacia_app::App;
use acacia_core::AssetState;
use acacia_core::{Asset, AssetId, ComponentTypeId, Resource};
use acacia_loader::{
    AssetLoader, AssetLoaderPlugin, AssetProvider, AssetServer, BinaryCatalog, CatalogEntry, GroupDescriptor,
    LoadContext, MemoryProvider,
};
use alloc::sync::Arc;
use core::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex};
use tracing_subscriber::{Layer, layer::SubscriberExt};

/// A scene file under the system temp directory, removed when the test ends.
struct SceneFile(std::path::PathBuf);

impl SceneFile {
    fn write(stem: &str, file: &NodeFile) -> Self {
        let path = std::env::temp_dir().join(format!("{stem}-{}.acacia", file.header.id));
        std::fs::write(&path, crate::binary::write::write_binary(file).unwrap()).unwrap();
        Self(path)
    }

    fn path(&self) -> &str {
        self.0.to_str().unwrap()
    }
}

impl Drop for SceneFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

struct SceneData;
impl Resource for SceneData {}
impl Asset for SceneData {
    const TYPE_NAME: &'static str = "test.scene-data";
}
struct SceneDataLoader;
impl AssetLoader for SceneDataLoader {
    type Asset = SceneData;
    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<SceneData, acacia_loader::AssetError> {
        let text = core::str::from_utf8(bytes).unwrap();
        if text == "missing" {
            return Err(acacia_loader::AssetError::NotFound(
                "readiness fixture asset is missing".into(),
            ));
        }
        if let Some(id) = text.strip_prefix("depends:") {
            ctx.add_dependency(id.parse().unwrap());
        }
        Ok(SceneData)
    }
    fn extensions(&self) -> &[&str] {
        &["scene-data"]
    }
}

#[derive(acacia_ecs::Component)]
#[component(clone = never)]
struct Reference;

fn app(root: AssetId, child: AssetId, failed: bool) -> App {
    app_with_gate(root, child, failed, None)
}

#[derive(Default)]
struct FetchGate {
    started: AtomicBool,
    released: Mutex<bool>,
    changed: Condvar,
}

impl FetchGate {
    fn release(&self) {
        *self.released.lock().unwrap() = true;
        self.changed.notify_all();
    }

    fn wait_started(&self) {
        let mut released = self.released.lock().unwrap();
        while !self.started.load(Ordering::SeqCst) {
            released = self.changed.wait(released).unwrap();
        }
    }
}

struct ReleaseFetch(Arc<FetchGate>);
impl Drop for ReleaseFetch {
    fn drop(&mut self) {
        self.0.release();
    }
}

struct SceneProvider {
    data: MemoryProvider,
    gates: Vec<(AssetId, Arc<FetchGate>)>,
}

impl AssetProvider for SceneProvider {
    fn can_serve(&self, group: &GroupDescriptor, entry: &CatalogEntry) -> bool {
        self.data.can_serve(group, entry)
    }

    fn fetch(&self, group: &GroupDescriptor, entry: &CatalogEntry) -> Result<Vec<u8>, acacia_loader::AssetError> {
        if let Some((_, gate)) = self.gates.iter().find(|(id, _)| *id == entry.asset_id) {
            let mut released = gate.released.lock().unwrap();
            gate.started.store(true, Ordering::SeqCst);
            gate.changed.notify_all();
            while !*released {
                released = gate.changed.wait(released).unwrap();
            }
        }
        self.data.fetch(group, entry)
    }
}

fn app_with_gate(root: AssetId, child: AssetId, failed: bool, gate: Option<Arc<FetchGate>>) -> App {
    let root_bytes = if failed {
        b"missing".to_vec()
    } else {
        format!("depends:{child}").into_bytes()
    };
    app_with_entries(&[
        (root, "root", root_bytes, None),
        (child, "child", b"leaf".to_vec(), gate),
    ])
}

type SceneEntrySpec<'a> = (AssetId, &'a str, Vec<u8>, Option<Arc<FetchGate>>);

fn app_with_entries(entries_spec: &[SceneEntrySpec<'_>]) -> App {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(AssetLoaderPlugin);
    app.world.register_component::<Reference>("Reference");
    let mut schema = acacia_api_desc::component_descriptor!(
        acacia_api_desc::DescriptorKey::new("test.readiness.Reference").unwrap(),
        "Reference",
        "Reference",
        acacia_api_desc::ComponentCategory::Rendering,
        acacia_api_desc::ComponentClassification::authoring(),
        acacia_api_desc::ComponentDimension::Any,
    );
    schema.fields = vec![acacia_api_desc::field_descriptor!(
        "Asset",
        "Asset",
        acacia_api_desc::FieldType::AssetRef { asset_type: None }
    )];
    app.world.resource_mut::<NodeComponentRegistry>().register_custom(
        NodeComponentDescriptor::with_component_descriptor(
            "Reference",
            schema,
            ComponentTypeId::of::<Reference>(),
            Arc::new(|world, entity, value| {
                let id = value.get("Asset").unwrap().as_str().unwrap().parse().unwrap();
                world.resource::<AssetServer>().load::<SceneData>(id);
                world.add_component(entity, Reference);
                Ok(())
            }),
            Vec::new(),
        ),
    );
    let entries: Vec<CatalogEntry> = entries_spec
        .iter()
        .map(|(asset_id, name, _, _)| CatalogEntry {
            asset_id: *asset_id,
            type_name: SceneData::TYPE_NAME.into(),
            content_group: acacia_loader::GroupId(0),
            offset: 0,
            compressed_size: 0,
            uncompressed_size: 0,
            dependencies: Vec::new(),
            keys: vec![format!("project://assets/{name}.scene-data")],
            labels: Vec::new(),
        })
        .collect();
    let groups = [GroupDescriptor {
        id: acacia_loader::GroupId(0),
        file: "scene-data".into(),
        compression: acacia_core::PackCompression::None,
        always_loaded: false,
    }];
    let catalog = BinaryCatalog::from_bytes(&BinaryCatalog::encode(&entries, &groups).unwrap()).unwrap();
    let mut provider = MemoryProvider::new();
    let mut gates = Vec::new();
    for (asset_id, _, bytes, gate) in entries_spec {
        provider.insert(*asset_id, bytes.clone());
        if let Some(gate) = gate {
            gates.push((*asset_id, gate.clone()));
        }
    }
    let mut server = app.world.resource_mut::<AssetServer>();
    server.register_loader(SceneDataLoader);
    server.add_catalog(catalog);
    server.add_provider(SceneProvider { data: provider, gates });
    app
}

fn scene(app: &App, asset: AssetId) -> NodeFile {
    scene_for_assets(app, &[asset])
}

fn scene_for_assets(app: &App, assets: &[AssetId]) -> NodeFile {
    let mut source = format!(
        "[node_file]\nid = \"{}\"\nname = \"Ready scene\"\nformat_version = {NODE_FORMAT}\n",
        uuid::Uuid::new_v4()
    );
    for (index, asset) in assets.iter().enumerate() {
        source.push_str(&format!(
            "[[node]]\nid = \"{}\"\nname = \"Reference{index}\"\ndimension = \"general\"\n\
             [node.components.Reference]\nAsset = \"{asset}\"\n",
            uuid::Uuid::new_v4()
        ));
    }
    let file = crate::parse_node_file(&source).unwrap();
    let (file, issues) = canonicalize_node_components(&file, &app.world.resource::<NodeComponentRegistry>());
    assert!(issues.is_empty(), "{issues:?}");
    file
}

#[test]
fn scene_activation_settles_references_before_creating_entities() {
    let (root, child) = (AssetId::new(), AssetId::new());
    let mut app = app(root, child, false);
    let file = scene(&app, root);
    let load = load_node_file_into_world(&mut app.world, &file).unwrap();
    assert_eq!(load.all_entities.len(), 1);
    let server = app.world.resource::<AssetServer>();
    for id in [root, child] {
        assert_eq!(
            server.get_untyped_handle(id).map(|handle| handle.state()),
            Some(AssetState::Loaded)
        );
    }
}

std::thread_local! {
    static MESSAGES: core::cell::RefCell<Option<Vec<String>>> =
        const { core::cell::RefCell::new(None) };
}

/// Records the messages logged on a thread while it captures.
struct ThreadMessages;
impl<S: tracing::Subscriber> Layer<S> for ThreadMessages {
    fn on_event(&self, event: &tracing::Event<'_>, _ctx: tracing_subscriber::layer::Context<'_, S>) {
        struct Message<'a>(&'a mut Vec<String>);
        impl tracing::field::Visit for Message<'_> {
            fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn core::fmt::Debug) {
                if field.name() == "message" {
                    self.0.push(format!("{value:?}"));
                }
            }
        }
        MESSAGES.with_borrow_mut(|lines| {
            if let Some(lines) = lines {
                event.record(&mut Message(lines));
            }
        });
    }
}

/// Messages `action` logs on this thread.
///
/// The subscriber is process-wide. Tracing caches whether a log site is
/// enabled the first time any thread reaches it, and asks that thread's
/// subscriber. Under a subscriber scoped to this thread, a test on another
/// thread reaching the site first would disable it here too.
fn capture_messages(action: impl FnOnce()) -> Vec<String> {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        tracing::subscriber::set_global_default(tracing_subscriber::registry().with(ThreadMessages))
            .expect("scene readiness tests own the process subscriber");
    });
    MESSAGES.set(Some(Vec::new()));
    action();
    MESSAGES.take().unwrap_or_default()
}

#[test]
fn failed_scene_assets_settle_and_report_the_error_once() {
    let (root, child) = (AssetId::new(), AssetId::new());
    let mut app = app(root, child, true);
    let messages = capture_messages(|| {
        for _ in 0..2 {
            let file = scene(&app, root);
            assert_eq!(
                load_node_file_into_world(&mut app.world, &file)
                    .unwrap()
                    .all_entities
                    .len(),
                1
            );
        }
    });
    assert_eq!(
        app.world
            .resource::<AssetServer>()
            .get_untyped_handle(root)
            .unwrap()
            .state(),
        AssetState::Failed
    );
    assert_eq!(
        messages
            .iter()
            .filter(|line| line.contains("readiness fixture asset is missing"))
            .count(),
        1,
        "{messages:?}"
    );
}

#[test]
fn an_uncatalogued_reference_settles_and_is_reported_once_when_instantiated() {
    let mut app = app(AssetId::new(), AssetId::new(), false);
    let unknown = AssetId::new();
    let lines = capture_messages(|| {
        let file = scene(&app, unknown);
        let loaded = load_node_file_into_world(&mut app.world, &file).unwrap();
        assert_eq!(loaded.all_entities.len(), 1);
        app.world.resource::<AssetServer>().drain_events();
    });
    assert_eq!(
        lines.iter().filter(|line| line.contains(&unknown.to_string())).count(),
        1,
        "{lines:?}"
    );
}

#[test]
fn authoring_scene_loads_remain_progressive() {
    let (root, child) = (AssetId::new(), AssetId::new());
    let mut app = app(root, child, false);
    let file = scene(&app, root);
    load_node_file_into_world_with_sources(&mut app.world, &file).unwrap();
    assert_eq!(
        app.world
            .resource::<AssetServer>()
            .get_untyped_handle(root)
            .unwrap()
            .state(),
        AssetState::Loading
    );
}

#[test]
fn runtime_scene_activation_waits_and_accepts_failed_references() {
    let (root, child) = (AssetId::new(), AssetId::new());
    let mut app = app(root, child, true);
    let file = scene(&app, root);
    let path = SceneFile::write("ready-scene", &file);
    let op = load_node_async(&mut app.world, path.path());
    let deadline = std::time::Instant::now() + core::time::Duration::from_secs(5);
    while !op.is_ready() && !op.has_failed() {
        assert!(std::time::Instant::now() < deadline);
        app.update();
    }
    assert!(
        op.is_ready(),
        "a failed reference must settle without failing the scene"
    );
    assert!(app.world.lookup_by_id(file.nodes[0].id).is_none());
    assert!(op.allow_activation());
    app.update();
    assert!(op.is_complete());
    assert!(app.world.lookup_by_id(file.nodes[0].id).is_some());
}

#[test]
fn a_runtime_scene_change_keeps_the_old_scene_until_the_new_closure_settles() {
    let (root, child) = (AssetId::new(), AssetId::new());
    let gate = Arc::new(FetchGate::default());
    let mut app = app_with_gate(root, child, false, Some(gate.clone()));
    let _release_on_failure = ReleaseFetch(gate.clone());
    let mut old = scene(&app, root);
    old.nodes[0].components.clear();
    let initial = load_node_file_into_world(&mut app.world, &old).unwrap();
    let old_entity = initial.root_entities[0];
    for &entity in &initial.all_entities {
        app.world.add_component(entity, crate::LoadedNodeOwner(initial.node_id));
    }
    app.world
        .resource_mut::<crate::LoadedNodeRegistry>()
        .register_node(crate::LoadedNode {
            node_id: initial.node_id,
            name: initial.node_name,
            path: "old.acacia".into(),
            root_entities: initial.root_entities,
        });
    let new = scene(&app, root);
    let path = SceneFile::write("ready-transition", &new);
    let operation = load_node_async(&mut app.world, path.path());
    let deadline = std::time::Instant::now() + core::time::Duration::from_secs(5);
    while !gate.started.load(Ordering::SeqCst) && std::time::Instant::now() < deadline {
        app.update();
        std::thread::yield_now();
    }
    let fetch_started = gate.started.load(Ordering::SeqCst);
    let old_survived = app.world.is_alive(old_entity);
    let new_was_absent = app.world.lookup_by_id(new.nodes[0].id).is_none();
    let ready_before_release = operation.is_ready();
    gate.release();
    let deadline = std::time::Instant::now() + core::time::Duration::from_secs(5);
    while !operation.is_ready() && !operation.has_failed() && std::time::Instant::now() < deadline {
        app.update();
        std::thread::yield_now();
    }
    let states = [root, child].map(|id| {
        app.world
            .resource::<AssetServer>()
            .get_untyped_handle(id)
            .map(|handle| handle.state())
    });
    if operation.is_ready() {
        assert!(crate::unload_node(&mut app.world, old.header.id));
        assert!(operation.allow_activation());
        app.update();
    }
    assert!(fetch_started, "the fixture did not hold the new scene's child asset");
    assert!(old_survived && new_was_absent && !ready_before_release);
    assert_eq!(states, [Some(AssetState::Loaded); 2]);
    assert!(operation.is_complete());
    assert!(!app.world.is_alive(old_entity));
    assert!(app.world.lookup_by_id(new.nodes[0].id).is_some());
}

#[test]
fn an_explicit_unrelated_async_load_does_not_delay_scene_activation() {
    let (root, child) = (AssetId::new(), AssetId::new());
    let gate = Arc::new(FetchGate::default());
    let mut app = app_with_gate(root, child, false, Some(gate.clone()));
    let _release_on_failure = ReleaseFetch(gate.clone());
    let handle = app.world.resource::<AssetServer>().load::<SceneData>(child);
    let mut file = scene(&app, root);
    file.nodes[0].components.clear();
    let loaded = load_node_file_into_world(&mut app.world, &file).unwrap();
    let state_at_activation = handle.state();
    gate.release();
    assert_eq!(loaded.all_entities.len(), 1);
    assert_eq!(state_at_activation, AssetState::Loading);
}

#[path = "scene_discovery.rs"]
mod discovery;
