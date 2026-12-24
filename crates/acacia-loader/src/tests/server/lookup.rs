#[test]
fn load_by_key_untyped_accepts_exact_project_asset_key() {
    let id = AssetId::new();
    let toml_str = format!(
        r#"
schema = {FIXTURE_CATALOG_SCHEMA}

[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["project://assets/ui/chrome/title-background.png"]
"#,
    );

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut provider = MemoryProvider::new();
    provider.insert(id, b"hello".to_vec());

    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    server.add_catalog(catalog);
    server.add_provider(provider);

    let handle = server
        .load_by_key_untyped("project://assets/ui/chrome/title-background.png")
        .unwrap();

    assert_eq!(handle.id(), id);
}

#[test]
fn load_missing_catalog_entry_fails() {
    let mut server = AssetServer::new();
    server.register_loader(TextLoader);

    let handle = server.load::<TextAsset>(AssetId::new());
    assert_eq!(handle.state(), AssetState::Failed);
}

#[test]
fn get_handle_returns_existing() {
    let mut server = AssetServer::new();
    server.register_loader(TextLoader);

    let id = AssetId::new();
    server.load_from_bytes::<TextAsset>(id, b"hi");

    let handle = server.get_handle::<TextAsset>(id).expect("should exist");
    assert_eq!(handle.id(), id);
}

#[test]
fn get_handle_returns_none_for_unknown() {
    let server = AssetServer::new();
    assert!(server.get_handle::<TextAsset>(AssetId::new()).is_none());
}

#[test]
fn canonical_handle_resolves_bare_handle_and_preserves_loaded_handle() {
    let mut server = AssetServer::new();
    server.register_loader(TextLoader);

    let id = AssetId::new();
    let loaded = server.load_from_bytes::<TextAsset>(id, b"hi");
    assert!(loaded.get().is_some());

    let bare = Handle::<TextAsset>::new(id);
    assert!(bare.get().is_none());
    let resolved = AssetServer::canonical_handle(Some(&server), &bare);
    assert_eq!(resolved.id(), id);
    assert!(resolved.get().is_some());

    let standalone = Handle::<TextAsset>::new(AssetId::new());
    assert!(standalone.set_loading());
    assert!(standalone.set_loaded(TextAsset {
        content: "local".to_string(),
    }));
    let preserved = AssetServer::canonical_handle(Some(&server), &standalone);
    assert_eq!(preserved.id(), standalone.id());
    assert!(preserved.get().is_some());
}

#[test]
fn entry_ids_matching_filters_catalog_entries_without_entry_clones() {
    let text_id = AssetId::new();
    let image_id = AssetId::new();
    let override_id = AssetId::new();
    let catalog_a = TomlCatalog::from_toml(&format!(
        r#"
schema = {FIXTURE_CATALOG_SCHEMA}

[[groups]]
id = 1
file = "group-a.bin"
compression = "none"

[[entries]]
asset_id = "{text_id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 1
uncompressed_size = 1
keys = ["project://assets/text/a.txt"]
labels = ["startup"]

[[entries]]
asset_id = "{image_id}"
type_name = "Image"
content_group = 1
offset = 1
compressed_size = 1
uncompressed_size = 1
keys = ["project://assets/image/a.png"]
labels = ["startup"]

[[entries]]
asset_id = "{override_id}"
type_name = "TextAsset"
content_group = 1
offset = 2
compressed_size = 1
uncompressed_size = 1
keys = ["project://assets/text/old.txt"]
labels = ["startup"]
"#,
    ))
    .unwrap();
    let catalog_b = TomlCatalog::from_toml(&format!(
        r#"
schema = {FIXTURE_CATALOG_SCHEMA}

[[groups]]
id = 2
file = "group-b.bin"
compression = "none"

[[entries]]
asset_id = "{override_id}"
type_name = "Image"
content_group = 2
offset = 0
compressed_size = 1
uncompressed_size = 1
keys = ["project://assets/image/override.png"]
labels = ["startup"]
"#,
    ))
    .unwrap();

    let mut server = AssetServer::new();
    server.add_catalog(catalog_a);
    server.add_catalog(catalog_b);

    let ids = server.entry_ids_matching(|entry| entry.type_name == "TextAsset");

    assert_eq!(ids, vec![text_id]);
}

#[test]
fn load_key_missing_key_returns_error() {
    let server = AssetServer::new();
    let result = server.load_key::<TextAsset>("nonexistent");
    assert!(result.is_err());
}

#[test]
fn failed_load_emits_failed_event() {
    let server = AssetServer::new();
    server.load_from_bytes::<TextAsset>(AssetId::new(), b"data");
    let events = server.drain_events();
    assert_eq!(events.len(), 1);
    assert!(matches!(&events[0], AssetEvent::Failed { .. }));
}

#[test]
fn drain_events_clears_queue() {
    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    server.load_from_bytes::<TextAsset>(AssetId::new(), b"a");
    server.load_from_bytes::<TextAsset>(AssetId::new(), b"b");

    let events = server.drain_events();
    assert_eq!(events.len(), 2);

    let events = server.drain_events();
    assert!(events.is_empty());
}

#[test]
fn connecting_frame_demand_reports_already_queued_work() {
    let server = AssetServer::new();
    server.push_event_sync(AssetEvent::Removed { id: AssetId::new() });
    let demand = acacia_app::FrameDemand::new(
        acacia_app::FrameUpdateMode::OnDemand,
        acacia_app::FrameRenderMode::OnDemand,
    );
    let _ = demand.take_work();

    server.connect_frame_demand(demand.clone());

    assert_eq!(
        demand.take_work(),
        acacia_app::FrameWork {
            update: true,
            render: true,
            timed: false,
        }
    );
}

#[test]
fn connecting_frame_demand_reports_already_pending_loads() {
    let server = AssetServer::new();
    let parent_id = AssetId::new();
    let parent_handle = Handle::<TextAsset>::new(parent_id);
    server.pending_tx.send(super::PendingLoad {
        parent_id,
        parent_handle: crate::UntypedHandle::from_typed(&parent_handle),
        decoded_data: Box::new(TextAsset {
            content: "parent".into(),
        }),
        resident_footprint: crate::ResidentFootprint::Unknown,
        dep_ids: vec![AssetId::new()],
        asset_type_id: AssetTypeId::of::<TextAsset>(),
        completion: super::PendingCompletion::Load,
    });
    assert_eq!(server.event_rx.len(), 0);
    assert_eq!(server.pending_rx.len(), 1);

    let demand = acacia_app::FrameDemand::new(
        acacia_app::FrameUpdateMode::OnDemand,
        acacia_app::FrameRenderMode::OnDemand,
    );
    let _ = demand.take_work();

    server.connect_frame_demand(demand.clone());

    assert_eq!(
        demand.take_work(),
        acacia_app::FrameWork {
            update: true,
            render: true,
            timed: false,
        }
    );
}

#[test]
#[cfg(feature = "hot-reload")]
fn hot_reload_queue_requests_frame_and_drains() {
    let server = AssetServer::new();
    let demand = acacia_app::FrameDemand::new(
        acacia_app::FrameUpdateMode::OnDemand,
        acacia_app::FrameRenderMode::OnDemand,
    );
    server.connect_frame_demand(demand.clone());
    let _ = demand.take_work();

    server.request_reload(AssetId::new(), b"new".to_vec());
    assert_eq!(
        demand.take_work(),
        acacia_app::FrameWork {
            update: true,
            render: true,
            timed: false,
        }
    );
    let reloads = server.drain_reload_requests();

    assert_eq!(reloads.len(), 1);
    assert!(server.drain_reload_requests().is_empty());
}

#[test]
fn pending_dependency_cycle_ids_finds_only_pending_cycles() {
    let a = AssetId::new();
    let b = AssetId::new();
    let c = AssetId::new();
    let outside = AssetId::new();

    let b_deps = [c];
    let c_deps = [b];
    let outside_deps = [a];
    let cycles = pending_dependency_cycle_ids([
        (a, &[][..]),
        (b, &b_deps[..]),
        (c, &c_deps[..]),
        (outside, &outside_deps[..]),
    ]);

    assert!(!cycles.contains(&a));
    assert!(cycles.contains(&b));
    assert!(cycles.contains(&c));
    assert!(!cycles.contains(&outside));
}

#[test]
fn pending_dependency_cycle_ids_ignores_non_pending_dependencies() {
    let a = AssetId::new();
    let external = AssetId::new();
    let deps = [external];

    let cycles = pending_dependency_cycle_ids([(a, &deps[..])]);

    assert!(cycles.is_empty());
}

#[test]
fn id_to_path_resolves_through_catalog() {
    let id = AssetId::new();
    let toml_str = format!(
        r#"
schema = {FIXTURE_CATALOG_SCHEMA}

[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["project://assets/textures/hero.png"]
"#,
    );

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut server = AssetServer::new();
    server.add_catalog(catalog);

    assert_eq!(
        server.id_to_path(id),
        Some("project://assets/textures/hero.png".to_string())
    );
}

#[test]
fn type_name_for_id_resolves_through_catalog() {
    let id = AssetId::new();
    let toml_str = format!(
        r#"
schema = {FIXTURE_CATALOG_SCHEMA}

[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["project://assets/data/hero.txt"]
"#,
    );

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut server = AssetServer::new();
    server.add_catalog(catalog);

    assert_eq!(server.type_name_for_id(id), Some("TextAsset".to_string()));
}

#[test]
fn id_to_path_returns_none_for_unknown() {
    let server = AssetServer::new();
    assert_eq!(server.id_to_path(AssetId::new()), None);
}

#[test]
fn catalog_dependency_queries_use_entry_metadata() {
    let parent_id = AssetId::new();
    let child_id = AssetId::new();
    let toml_str = format!(
        r#"
schema = {FIXTURE_CATALOG_SCHEMA}

[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{parent_id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 6
uncompressed_size = 6
keys = ["project://assets/parent.txt"]
dependencies = ["{child_id}", "{child_id}"]

[[entries]]
asset_id = "{child_id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["project://assets/child.txt"]
"#,
    );

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut server = AssetServer::new();
    server.add_catalog(catalog);

    assert_eq!(server.dependencies_of(parent_id), vec![child_id]);
    assert_eq!(server.dependents_of(child_id), vec![parent_id]);
}

fn catalog_entry_with_keys(keys: &[&str]) -> crate::catalog::CatalogEntry {
    crate::catalog::CatalogEntry {
        asset_id: AssetId::new(),
        type_name: "Image".to_string(),
        content_group: GroupId(1),
        offset: 0,
        compressed_size: 1,
        uncompressed_size: 1,
        dependencies: Vec::new(),
        keys: keys.iter().map(|key| (*key).to_string()).collect(),
        labels: Vec::new(),
    }
}

/// An importer's primary output carries no `#fragment`, so its loader
/// extension is the extension of the *source* file the importer consumed --
/// `spriteatlas` for an atlas page, never the artifact's own encoding. A
/// loader that dispatches on this name alone cannot read a packed build.
#[test]
fn catalog_entry_extension_of_a_fragmentless_key_is_the_source_extension() {
    let entry = catalog_entry_with_keys(&["project://assets/sprites/bodies.spriteatlas"]);

    assert_eq!(
        catalog_entry_extension(&entry),
        Some("spriteatlas".to_string())
    );
    assert!(catalog_entry_fragment(&entry).is_none());
}

#[test]
fn catalog_entry_extension_prefers_a_fragment_extension() {
    let entry = catalog_entry_with_keys(&["project://assets/sprites/bodies.spriteatlas#page0.png"]);

    assert_eq!(catalog_entry_extension(&entry), Some("png".to_string()));
    assert!(catalog_entry_fragment(&entry).is_some());
}

fn captured_error_logs(run: impl FnOnce()) -> Vec<String> {
    use core::cell::RefCell;
    use std::sync::Once;

    thread_local! {
        static CAPTURED: RefCell<Option<Vec<(tracing::Level, String)>>> = const { RefCell::new(None) };
    }

    struct Logs;

    impl tracing::Subscriber for Logs {
        fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
            true
        }

        fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }

        fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}

        fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}

        fn event(&self, event: &tracing::Event<'_>) {
            struct Message(String);
            impl tracing::field::Visit for Message {
                fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn core::fmt::Debug) {
                    if field.name() == "message" {
                        self.0 = format!("{value:?}");
                    }
                }
            }
            CAPTURED.with_borrow_mut(|captured| {
                if let Some(captured) = captured {
                    let mut message = Message(String::new());
                    event.record(&mut message);
                    captured.push((*event.metadata().level(), message.0));
                }
            });
        }

        fn enter(&self, _: &tracing::span::Id) {}

        fn exit(&self, _: &tracing::span::Id) {}
    }

    static INSTALL: Once = Once::new();
    // Global rather than scoped: tracing caches callsite interest from the
    // first thread that reaches a callsite without a subscriber.
    INSTALL.call_once(|| tracing::subscriber::set_global_default(Logs).unwrap());
    CAPTURED.set(Some(Vec::new()));
    run();
    CAPTURED
        .take()
        .unwrap()
        .into_iter()
        .filter(|(level, _)| *level == tracing::Level::ERROR)
        .map(|(_, message)| message)
        .collect()
}

#[test]
fn report_failure_once_logs_error_only_on_first_report() {
    let id = AssetId::new();
    let server = AssetServer::new();
    let error = AssetError::NotFound("missing file".to_string());

    let first = captured_error_logs(|| {
        server.report_failure_once(id, Some(&error));
    });
    assert_eq!(first.len(), 1, "{first:?}");
    assert!(first[0].contains("missing file"), "{first:?}");

    let second = captured_error_logs(|| {
        server.report_failure_once(id, Some(&error));
    });
    assert!(second.is_empty(), "duplicate failure should not log: {second:?}");

    let missing_id = AssetId::new();
    let missing_first = captured_error_logs(|| {
        server.report_failure_once(missing_id, None);
    });
    assert_eq!(missing_first.len(), 1, "{missing_first:?}");
    assert!(missing_first[0].contains("is missing"), "{missing_first:?}");

    let missing_second = captured_error_logs(|| {
        server.report_failure_once(missing_id, None);
    });
    assert!(
        missing_second.is_empty(),
        "duplicate missing log should not repeat: {missing_second:?}"
    );
}
