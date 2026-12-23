// -----------------------------------------------------------------------
// Dependency loading tests
// -----------------------------------------------------------------------

/// A loader that records dependencies listed in the byte content.
/// Format: "content|dep_id1,dep_id2,..."
struct DepTextLoader;
impl AssetLoader for DepTextLoader {
    type Asset = TextAsset;
    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<TextAsset, AssetError> {
        let s = String::from_utf8(bytes.to_vec())
            .map_err(|e| AssetError::Deserialize(e.to_string()))?;
        if let Some((content, deps_str)) = s.split_once('|') {
            for dep in deps_str.split(',').filter(|s| !s.is_empty()) {
                let dep_id: AssetId = dep
                    .parse()
                    .map_err(|e| AssetError::Deserialize(format!("{e:?}")))?;
                ctx.add_dependency(dep_id);
            }
            Ok(TextAsset {
                content: content.to_string(),
            })
        } else {
            Ok(TextAsset { content: s })
        }
    }
    fn extensions(&self) -> &[&str] {
        &["txt"]
    }
}

fn make_dep_catalog(entries: &[(AssetId, &str, &[AssetId])]) -> (String, MemoryProvider) {
    let mut toml = format!(
        "schema = {FIXTURE_CATALOG_SCHEMA}\n\n[[groups]]\n\
         id = 1\nfile = \"group.bin\"\ncompression = \"none\"\n\n"
    );
    let mut provider = MemoryProvider::new();
    for (id, content, deps) in entries {
        let deps_toml: Vec<String> = deps.iter().map(|d| format!("\"{d}\"")).collect();
        let dep_str: String = deps
            .iter()
            .map(|d| d.to_string())
            .collect::<Vec<_>>()
            .join(",");
        let data = if deps.is_empty() {
            content.to_string()
        } else {
            format!("{content}|{dep_str}")
        };
        let data_bytes = data.as_bytes();
        toml.push_str(&format!(
                "[[entries]]\nasset_id = \"{id}\"\ntype_name = \"TextAsset\"\ncontent_group = 1\noffset = 0\ncompressed_size = {}\nuncompressed_size = {}\nkeys = [\"project://assets/{id}.txt\"]\ndependencies = [{}]\n\n",
                data_bytes.len(),
                data_bytes.len(),
                deps_toml.join(", "),
            ));
        provider.insert(*id, data_bytes.to_vec());
    }
    (toml, provider)
}

#[test]
fn sync_load_from_bytes_with_dependency_waits_for_dependency() {
    let parent_id = AssetId::new();
    let child_id = AssetId::new();
    let (toml_str, provider) =
        make_dep_catalog(&[(parent_id, "parent", &[child_id]), (child_id, "child", &[])]);

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut server = AssetServer::new();
    server.register_loader(DepTextLoader);
    server.add_catalog(catalog);
    server.add_provider(provider);

    let bytes = format!("parent|{child_id}");
    let handle = server.load_from_bytes::<TextAsset>(parent_id, bytes.as_bytes());

    assert_eq!(
        handle.state(),
        AssetState::Loading,
        "parent must stay Loading until its dependency is loaded"
    );

    let start = std::time::Instant::now();
    while handle.state() == AssetState::Loading {
        if start.elapsed() > core::time::Duration::from_secs(5) {
            panic!("timed out waiting for sync dependency resolution");
        }
        server.process_dependencies();
        std::thread::sleep(core::time::Duration::from_millis(10));
    }

    assert_eq!(handle.state(), AssetState::Loaded);
    assert_eq!(handle.get().unwrap().content, "parent");
    let child = server
        .get_handle::<TextAsset>(child_id)
        .expect("child should have been auto-started");
    assert_eq!(child.state(), AssetState::Loaded);
    assert_eq!(child.get().unwrap().content, "child");
}

#[test]
fn reload_with_new_loader_dependency_completes_after_dependency_loads() {
    let parent_id = AssetId::new();
    let child_id = AssetId::new();
    let (toml_str, provider) =
        make_dep_catalog(&[(parent_id, "parent", &[]), (child_id, "child", &[])]);

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut server = AssetServer::new();
    server.register_loader(DepTextLoader);
    server.add_catalog(catalog);
    server.add_provider(provider);

    let handle = server.load_from_bytes::<TextAsset>(parent_id, b"old");
    assert_eq!(handle.state(), AssetState::Loaded);
    assert_eq!(handle.get().unwrap().content, "old");

    let bytes = format!("new|{child_id}");
    server.perform_reload(parent_id, bytes.as_bytes()).unwrap();

    #[cfg(feature = "async-loading")]
    assert_eq!(
        handle.get().unwrap().content,
        "old",
        "old asset should remain live until reload dependencies finish"
    );

    #[cfg(not(feature = "async-loading"))]
    assert_eq!(
        handle.get().unwrap().content,
        "new",
        "synchronous dependency loading should complete the reload immediately"
    );

    let start = std::time::Instant::now();
    while handle.get().unwrap().content != "new" {
        if start.elapsed() > core::time::Duration::from_secs(5) {
            panic!("timed out waiting for pending reload dependency resolution");
        }
        server.process_dependencies();
        std::thread::sleep(core::time::Duration::from_millis(10));
    }

    assert_eq!(handle.state(), AssetState::Loaded);
    assert!(server
        .drain_events()
        .iter()
        .any(|event| matches!(event, AssetEvent::Reloaded { id } if *id == parent_id)));
}

#[test]
fn dependency_with_unregistered_catalog_type_fails_parent() {
    let parent_id = AssetId::new();
    let child_id = AssetId::new();
    let parent_bytes = format!("parent|{child_id}");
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
compressed_size = {}
uncompressed_size = {}
keys = ["project://assets/parent.txt"]

[[entries]]
asset_id = "{child_id}"
type_name = "UnknownDependencyAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["project://assets/child.unknown"]
"#,
        parent_bytes.len(),
        parent_bytes.len(),
    );

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut server = AssetServer::new();
    server.register_loader(DepTextLoader);
    server.add_catalog(catalog);

    let handle = server.load_from_bytes::<TextAsset>(parent_id, parent_bytes.as_bytes());

    assert_eq!(handle.state(), AssetState::Failed);
    assert!(matches!(
        handle.error().as_deref(),
        Some(AssetError::NoLoader(_))
    ));
    assert!(server.get_untyped_handle(child_id).is_none());

    let events = server.drain_events();
    assert!(events
        .iter()
        .any(|event| matches!(event, AssetEvent::Failed { id, .. } if *id == parent_id)));
}

#[test]
fn dependency_with_unregistered_type_does_not_fall_back_to_extension() {
    let parent_id = AssetId::new();
    let child_id = AssetId::new();
    let parent_bytes = format!("parent|{child_id}");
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
compressed_size = {}
uncompressed_size = {}
keys = ["project://assets/parent.txt"]

[[entries]]
asset_id = "{child_id}"
type_name = "UnknownDependencyAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["project://assets/child.txt"]
"#,
        parent_bytes.len(),
        parent_bytes.len(),
    );

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut server = AssetServer::new();
    server.register_loader(DepTextLoader);
    server.add_catalog(catalog);

    let handle = server.load_from_bytes::<TextAsset>(parent_id, parent_bytes.as_bytes());

    assert_eq!(handle.state(), AssetState::Failed);
    assert!(matches!(
        handle.error().as_deref(),
        Some(AssetError::NoLoader(_))
    ));
    assert!(server.get_untyped_handle(child_id).is_none());
}

#[test]
fn missing_dependency_fails_parent_instead_of_staying_pending() {
    let parent_id = AssetId::new();
    let child_id = AssetId::new();
    let (toml_str, _provider) =
        make_dep_catalog(&[(parent_id, "parent", &[child_id]), (child_id, "child", &[])]);

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut server = AssetServer::new();
    server.register_loader(DepTextLoader);
    server.add_catalog(catalog);

    let child = server.load_from_bytes::<TextAsset>(child_id, b"child");
    assert_eq!(child.state(), AssetState::Loaded);
    server.mark_missing(child_id);
    server.drain_events();

    let bytes = format!("parent|{child_id}");
    let parent = server.load_from_bytes::<TextAsset>(parent_id, bytes.as_bytes());

    assert_eq!(parent.state(), AssetState::Failed);
    assert!(matches!(
        parent.error().as_deref(),
        Some(AssetError::NotFound(_))
    ));
    assert!(server
        .drain_events()
        .iter()
        .any(|event| matches!(event, AssetEvent::Failed { id, .. } if *id == parent_id)));
}

#[test]
fn dep_auto_load_simple() {
    let parent_id = AssetId::new();
    let child_id = AssetId::new();
    let (toml_str, provider) =
        make_dep_catalog(&[(parent_id, "parent", &[child_id]), (child_id, "child", &[])]);

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut server = AssetServer::new();
    server.register_loader(DepTextLoader);
    server.add_catalog(catalog);
    server.add_provider(provider);

    let handle = server.load::<TextAsset>(parent_id);

    // Parent stays Loading until deps resolve. Poll process_dependencies.
    let start = std::time::Instant::now();
    while handle.state() != AssetState::Loaded {
        if start.elapsed() > core::time::Duration::from_secs(5) {
            panic!(
                "timed out, parent={:?}, child={:?}",
                handle.state(),
                server.get_handle::<TextAsset>(child_id).map(|h| h.state())
            );
        }
        server.process_dependencies();
        std::thread::sleep(core::time::Duration::from_millis(10));
    }

    assert_eq!(handle.get().unwrap().content, "parent");
    let child = server
        .get_handle::<TextAsset>(child_id)
        .expect("child should exist");
    assert_eq!(child.state(), AssetState::Loaded);
}

#[test]
fn catalog_dependencies_delay_parent_until_loaded() {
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
dependencies = ["{child_id}"]

[[entries]]
asset_id = "{child_id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["project://assets/child.txt#main.txt"]
"#,
    );

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut provider = MemoryProvider::new();
    provider.insert(parent_id, b"parent".to_vec());
    provider.insert(child_id, b"child".to_vec());

    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    server.add_catalog(catalog);
    server.add_provider(provider);

    let handle = server.load::<TextAsset>(parent_id);

    let start = std::time::Instant::now();
    while handle.state() != AssetState::Loaded {
        if start.elapsed() > core::time::Duration::from_secs(5) {
            panic!("timed out waiting for catalog dependency");
        }
        server.process_dependencies();
        std::thread::sleep(core::time::Duration::from_millis(10));
    }

    assert_eq!(handle.get().unwrap().content, "parent");
    let child = server
        .get_handle::<TextAsset>(child_id)
        .expect("child should be auto-loaded from catalog dependency");
    assert_eq!(child.get().unwrap().content, "child");
}

#[test]
fn dep_diamond() {
    //   A
    //  / \
    // B   C
    //  \ /
    //   D
    let a = AssetId::new();
    let b = AssetId::new();
    let c = AssetId::new();
    let d = AssetId::new();
    let (toml_str, provider) = make_dep_catalog(&[
        (a, "A", &[b, c]),
        (b, "B", &[d]),
        (c, "C", &[d]),
        (d, "D", &[]),
    ]);

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut server = AssetServer::new();
    server.register_loader(DepTextLoader);
    server.add_catalog(catalog);
    server.add_provider(provider);

    let ha = server.load::<TextAsset>(a);

    let start = std::time::Instant::now();
    while ha.state() != AssetState::Loaded {
        if start.elapsed() > core::time::Duration::from_secs(5) {
            panic!("timed out waiting for diamond dep resolution");
        }
        server.process_dependencies();
        std::thread::sleep(core::time::Duration::from_millis(10));
    }

    assert_eq!(ha.get().unwrap().content, "A");
    let snapshot = server.resident_memory();
    assert_eq!(
        snapshot.referenced.allocations + snapshot.unreferenced.allocations,
        4
    );
    let expected = [a, b, c, d]
        .into_iter()
        .map(|id| server.resident_footprint(id).unwrap().bytes())
        .sum::<u64>();
    assert_eq!(
        snapshot.total_bytes(),
        expected,
        "shared dependency is counted once"
    );
    assert_eq!(
        server
            .get_handle::<TextAsset>(d)
            .unwrap()
            .get()
            .unwrap()
            .content,
        "D"
    );
}

#[test]
fn dep_circular_detected_and_failed() {
    // A -> B -> A (circular)
    let a = AssetId::new();
    let b = AssetId::new();
    let (toml_str, provider) = make_dep_catalog(&[(a, "A", &[b]), (b, "B", &[a])]);

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut server = AssetServer::new();
    server.register_loader(DepTextLoader);
    server.add_catalog(catalog);
    server.add_provider(provider);

    let ha = server.load::<TextAsset>(a);

    // Both A and B depend on each other. Cycle detection should fail them.
    let start = std::time::Instant::now();
    while ha.state() == AssetState::Loading {
        if start.elapsed() > core::time::Duration::from_secs(5) {
            panic!("circular dep caused hang");
        }
        server.process_dependencies();
        std::thread::sleep(core::time::Duration::from_millis(10));
    }
    assert_eq!(ha.state(), AssetState::Failed);
}

#[test]
fn dep_failure_cascades_to_parent() {
    let parent_id = AssetId::new();
    let child_id = AssetId::new();

    // Parent depends on child, but child has no data in provider -> fails.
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
compressed_size = {}
uncompressed_size = {}
keys = ["project://assets/{parent_id}.txt"]

[[entries]]
asset_id = "{child_id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["project://assets/{child_id}.txt"]
"#,
        format!("parent|{child_id}").len(),
        format!("parent|{child_id}").len(),
    );

    let mut provider = MemoryProvider::new();
    provider.insert(parent_id, format!("parent|{child_id}").into_bytes());
    // child_id intentionally NOT inserted -> fetch will fail

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut server = AssetServer::new();
    server.register_loader(DepTextLoader);
    server.add_catalog(catalog);
    server.add_provider(provider);

    let handle = server.load::<TextAsset>(parent_id);

    let start = std::time::Instant::now();
    while handle.state() == AssetState::Loading {
        if start.elapsed() > core::time::Duration::from_secs(5) {
            panic!("timed out waiting for failure cascade");
        }
        server.process_dependencies();
        std::thread::sleep(core::time::Duration::from_millis(10));
    }

    assert_eq!(handle.state(), AssetState::Failed);
}

#[test]
fn reload_with_new_dependency_fails_without_emitting_reloaded() {
    let mut server = AssetServer::new();
    server.register_loader(DepTextLoader);

    let id = AssetId::new();
    let dep_id = AssetId::new();
    let handle = server.load_from_bytes::<TextAsset>(id, b"old");
    assert_eq!(handle.state(), AssetState::Loaded);
    assert_eq!(handle.get().unwrap().content, "old");
    server.drain_events();

    let reload_bytes = format!("new|{dep_id}");
    let result = server.perform_reload(id, reload_bytes.as_bytes());

    assert!(matches!(result, Err(AssetError::NotFound(_))));
    assert_eq!(handle.state(), AssetState::Loaded);
    assert_eq!(handle.get().unwrap().content, "old");
    let events = server.drain_events();
    assert!(events
        .iter()
        .all(|event| !matches!(event, AssetEvent::Reloaded { id: event_id } if *event_id == id)));
    assert!(events.iter().any(
        |event| matches!(event, AssetEvent::ReloadFailed { id: event_id, .. } if *event_id == id)
    ));
}

#[test]
fn a_load_is_in_flight_until_its_dependencies_resolve() {
    let parent_id = AssetId::new();
    let child_id = AssetId::new();
    let (toml_str, provider) =
        make_dep_catalog(&[(parent_id, "parent", &[child_id]), (child_id, "child", &[])]);
    let mut server = AssetServer::new();
    server.register_loader(DepTextLoader);
    server.add_catalog(TomlCatalog::from_toml(&toml_str).unwrap());
    server.add_provider(provider);
    assert!(!server.has_loads_in_flight(), "nothing has started loading");

    let bytes = format!("parent|{child_id}");
    let handle = server.load_from_bytes::<TextAsset>(parent_id, bytes.as_bytes());
    assert!(
        server.has_loads_in_flight(),
        "the parent waits on its dependency"
    );

    let start = std::time::Instant::now();
    while handle.state() == AssetState::Loading {
        assert!(
            start.elapsed() < core::time::Duration::from_secs(5),
            "timed out waiting for the dependency"
        );
        server.process_dependencies();
        std::thread::sleep(core::time::Duration::from_millis(10));
    }

    assert_eq!(handle.state(), AssetState::Loaded);
    assert!(
        !server.has_loads_in_flight(),
        "every load finished with the parent"
    );
}

/// A server holding a loaded parent whose decode named `child` as a
/// dependency, and the loaded child, which nothing references.
fn loaded_parent_with_child() -> (AssetServer, Handle<TextAsset>, AssetId, AssetId) {
    let parent_id = AssetId::new();
    let child_id = AssetId::new();
    let (toml_str, provider) =
        make_dep_catalog(&[(parent_id, "parent", &[]), (child_id, "child", &[])]);
    let mut server = AssetServer::new();
    server.register_loader(DepTextLoader);
    server.add_catalog(TomlCatalog::from_toml(&toml_str).unwrap());
    server.add_provider(provider);

    let bytes = format!("parent|{child_id}");
    let parent = server.load_from_bytes::<TextAsset>(parent_id, bytes.as_bytes());
    let start = std::time::Instant::now();
    while parent.state() != AssetState::Loaded {
        assert!(
            start.elapsed() < core::time::Duration::from_secs(5),
            "timed out waiting for the parent, which is {:?}",
            parent.state()
        );
        server.process_dependencies();
        std::thread::sleep(core::time::Duration::from_millis(10));
    }
    let child = server.get_untyped_handle(child_id).expect("child was started");
    assert_eq!((child.state(), child.ref_count()), (AssetState::Loaded, 0));
    (server, parent, parent_id, child_id)
}

#[test]
fn an_unreferenced_dependency_stays_while_its_parent_is_loaded() {
    let (server, parent, _, child_id) = loaded_parent_with_child();

    assert_eq!(server.run_eviction(0), Vec::<AssetId>::new());
    assert!(server.get_untyped_handle(child_id).is_some());
    assert_eq!(parent.get().unwrap().content, "parent");
}

#[test]
fn one_eviction_run_frees_a_parent_and_then_its_dependency() {
    let (server, parent, parent_id, child_id) = loaded_parent_with_child();
    drop(parent);

    assert_eq!(server.run_eviction(0), vec![parent_id, child_id]);
    assert_eq!(server.dependents_of(child_id), Vec::<AssetId>::new());
}

#[test]
fn an_eviction_run_within_budget_after_the_parent_keeps_the_dependency() {
    let (server, parent, parent_id, child_id) = loaded_parent_with_child();
    drop(parent);
    server.update_eviction_pool();
    let parent_bytes = server.eviction_pool_bytes();

    assert_eq!(server.run_eviction(parent_bytes - 1), vec![parent_id]);
    assert!(server.get_untyped_handle(child_id).is_some());
}
