// -----------------------------------------------------------------------
// A document that will not arrive. The canvas that asked for it never
// mounts, and a canvas that never mounts draws nothing: without a line
// saying so, the whole failure reaches a player as a blank window and a
// developer as empty output. What is asserted here is that the line exists,
// that it names who is waiting and what to go and fix, and that it is said
// once rather than on every frame a canvas is visited.
// -----------------------------------------------------------------------

use std::sync::Mutex;
use tracing::field::Field;
use tracing::subscriber::DefaultGuard;
use tracing::{Event, Subscriber};
use tracing_subscriber::layer::{Context, SubscriberExt};
use tracing_subscriber::Layer;

/// Errors and per-canvas debug context written on this thread.
#[derive(Clone, Default)]
struct ErrorCapture {
    events: std::sync::Arc<Mutex<Vec<String>>>,
}

impl ErrorCapture {
    fn lines(&self) -> Vec<String> {
        self.events
            .lock()
            .expect("no test panicked holding it")
            .clone()
    }
}

impl<S: Subscriber> Layer<S> for ErrorCapture {
    fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
        if *event.metadata().level() != tracing::Level::ERROR
            && event.metadata().target() != "acacia_ui::mount"
        {
            return;
        }
        struct Visit(String);
        impl tracing::field::Visit for Visit {
            fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
                use std::fmt::Write as _;
                let _ = write!(self.0, "{}={:?} ", field.name(), value);
            }
        }
        let mut visit = Visit(String::new());
        event.record(&mut visit);
        let line = format!("{} {}", event.metadata().target(), visit.0);
        self.events
            .lock()
            .expect("no test panicked holding it")
            .push(line);
    }
}

/// AssetServer reports the error once; per-canvas context is a debug event.
fn capture_mount_context() -> (ErrorCapture, DefaultGuard) {
    let capture = ErrorCapture::default();
    let subscriber = tracing_subscriber::registry().with(capture.clone());
    let guard = acacia_tracing_test_support::set_subscriber(subscriber);
    (capture, guard)
}

/// The catalog a shipped game has: it can turn the id a handle carries back
/// into the path the document was authored at, which is the half of the
/// diagnostic anybody can act on.
struct DocumentCatalog(Vec<acacia_loader::CatalogEntry>);

impl acacia_loader::Catalog for DocumentCatalog {
    fn resolve_id(&self, id: AssetId) -> Option<&acacia_loader::CatalogEntry> {
        self.0.iter().find(|entry| entry.asset_id == id)
    }

    fn resolve_key(&self, key: &str) -> Option<&acacia_loader::CatalogEntry> {
        self.0
            .iter()
            .find(|entry| entry.keys.iter().any(|entry_key| entry_key == key))
    }

    fn resolve_label(&self, _label: &str) -> Vec<&acacia_loader::CatalogEntry> {
        Vec::new()
    }

    fn group_descriptor(
        &self,
        _id: acacia_loader::GroupId,
    ) -> Option<&acacia_loader::GroupDescriptor> {
        None
    }

    fn all_entries(&self) -> &[acacia_loader::CatalogEntry] {
        &self.0
    }
}

fn catalogued(id: AssetId, path: &str) -> acacia_loader::CatalogEntry {
    use acacia_core::Asset as _;
    acacia_loader::CatalogEntry {
        asset_id: id,
        type_name: acacia_node::NodeAsset::TYPE_NAME.to_string(),
        content_group: acacia_loader::GroupId(1),
        offset: 0,
        compressed_size: 0,
        uncompressed_size: 0,
        dependencies: Vec::new(),
        keys: vec![path.to_string()],
        labels: Vec::new(),
    }
}

/// A handle whose bytes were read and refused, the way the loader leaves one.
fn refused_document_handle() -> Handle<NodeAsset> {
    let handle = Handle::<NodeAsset>::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&handle));
    assert!(acacia_loader::engine::handle_set_failed(&handle, std::sync::Arc::new(
        acacia_loader::error::AssetError::Deserialize("ui node document: no nodes".into())
    )));
    handle
}

/// A world with one overlay canvas per named document, and a server that can
/// name each document's path.
fn canvases_waiting(
    documents: &[(&str, &Handle<NodeAsset>)],
) -> (acacia_ecs::World, Vec<acacia_core::Entity>) {
    let mut world = acacia_ecs::World::new();
    world.register_event::<AssetEvent>();
    world.register_component::<UICanvas>("UICanvas");
    world.insert_resource(UIDocumentStore::new());

    let mut server = acacia_loader::AssetServer::new();
    server.add_catalog(DocumentCatalog(
        documents
            .iter()
            .map(|(path, handle)| catalogued(handle.id(), path))
            .collect(),
    ));
    world.insert_resource(server);

    let mut entities = Vec::new();
    for (_, handle) in documents {
        let entity = world.spawn();
        world.add_component(entity, overlay_canvas((*handle).clone()));
        entities.push(entity);
    }
    (world, entities)
}

#[test]
fn a_canvas_whose_document_will_not_load_says_so_once() {
    let handle = refused_document_handle();
    let (mut world, entities) = canvases_waiting(&[("project://ui/title.html", &handle)]);
    let (errors, _guard) = capture_mount_context();

    for _ in 0..4 {
        ui_canvas_sync_system(&mut world);
    }

    let lines = errors.lines();
    assert_eq!(lines.len(), 1, "once, not once a frame: {lines:?}");
    let line = &lines[0];
    assert!(
        line.starts_with("acacia_ui::mount"),
        "the line is filed under mounting, which is what did not happen: {line}"
    );
    assert!(
        line.contains(&format!("{:?}", entities[0])),
        "the line names who is waiting: {line}"
    );
    assert!(
        line.contains("project://ui/title.html"),
        "the line names what to go and fix: {line}"
    );
    assert!(
        line.contains("failed to load"),
        "the line says which way it went wrong: {line}"
    );
}

/// The document was there when the canvas mounted and is not there now. The
/// canvas must stop drawing the deleted document and explain why it disappeared.
#[test]
fn a_document_deleted_under_a_mounted_canvas_is_reported_too() {
    let handle = loaded_document_handle(r#"<div id="a">hi</div>"#);
    let (mut world, entities) = canvases_waiting(&[("project://ui/hud.html", &handle)]);
    let (errors, _guard) = capture_mount_context();

    ui_canvas_sync_system(&mut world);
    assert!(
        errors.lines().is_empty(),
        "a canvas that mounts is not worth a word: {:?}",
        errors.lines()
    );

    acacia_loader::engine::handle_set_missing(&handle);
    for _ in 0..3 {
        ui_canvas_sync_system(&mut world);
    }
    assert!(world
        .resource::<UIDocumentStore>()
        .get(entities[0])
        .is_none());

    let lines = errors.lines();
    assert_eq!(lines.len(), 1, "once, not once a frame: {lines:?}");
    assert!(
        lines[0].contains(&format!("{:?}", entities[0]))
            && lines[0].contains("project://ui/hud.html")
            && lines[0].contains("is missing"),
        "a document that is gone is named the same way one that will not read is: {}",
        lines[0]
    );
}

#[test]
fn a_document_available_in_the_ui_cache_is_not_reported_as_unmounted() {
    let handle = refused_document_handle();
    let (mut world, entities) = canvases_waiting(&[("project://ui/cached.html", &handle)]);
    let document = loaded_document_handle("<div>cached document</div>")
        .get()
        .unwrap();
    let mut assets = acacia_ui_mount::UIDocumentAssets::default();
    assets.insert(handle.id(), document.as_ref().clone());
    world.insert_resource(assets);
    let (errors, _guard) = capture_mount_context();

    for _ in 0..3 {
        ui_canvas_sync_system(&mut world);
    }
    assert!(world
        .resource::<UIDocumentStore>()
        .get(entities[0])
        .is_some());
    assert!(errors.lines().is_empty(), "{:?}", errors.lines());
}

/// One broken document shared by two canvases is still two canvases nobody
/// can see, and the pair is what a reader needs to know how much of the
/// screen is missing.
#[test]
fn each_canvas_left_waiting_is_owed_its_own_line() {
    let title = refused_document_handle();
    let hud = refused_document_handle();
    let (mut world, entities) = canvases_waiting(&[
        ("project://ui/title.html", &title),
        ("project://ui/hud.html", &hud),
    ]);
    let (errors, _guard) = capture_mount_context();

    for _ in 0..3 {
        ui_canvas_sync_system(&mut world);
    }

    let lines = errors.lines();
    assert_eq!(lines.len(), 2, "one line each, said once each: {lines:?}");
    for (entity, path) in entities
        .iter()
        .zip(["project://ui/title.html", "project://ui/hud.html"])
    {
        assert!(
            lines
                .iter()
                .any(|line| line.contains(&format!("{entity:?}")) && line.contains(path)),
            "{entity:?} waiting on {path} is named: {lines:?}"
        );
    }
}

/// Without a catalog there is no path to give, so the line falls back to the
/// only name the handle has. A canvas nobody can see is worth saying even
/// when saying it is awkward.
#[test]
fn a_document_no_catalog_can_name_is_reported_by_its_id() {
    let handle = refused_document_handle();
    let mut world = acacia_ecs::World::new();
    world.register_event::<AssetEvent>();
    world.register_component::<UICanvas>("UICanvas");
    world.insert_resource(UIDocumentStore::new());
    let entity = world.spawn();
    world.add_component(entity, overlay_canvas(handle.clone()));
    let (errors, _guard) = capture_mount_context();

    ui_canvas_sync_system(&mut world);

    let lines = errors.lines();
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains(&handle.id().to_string()), "{}", lines[0]);
}
