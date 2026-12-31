// -----------------------------------------------------------------------
// When dependencies start and when their parents complete
// -----------------------------------------------------------------------

/// A provider that counts the assets fetched from it.
struct CountingProvider {
    assets: MemoryProvider,
    fetched: Arc<core::sync::atomic::AtomicUsize>,
}

impl crate::provider::AssetProvider for CountingProvider {
    fn can_serve(&self, group: &crate::catalog::GroupDescriptor, entry: &crate::catalog::CatalogEntry) -> bool {
        self.assets.can_serve(group, entry)
    }

    fn fetch(
        &self,
        group: &crate::catalog::GroupDescriptor,
        entry: &crate::catalog::CatalogEntry,
    ) -> Result<Vec<u8>, AssetError> {
        self.fetched.fetch_add(1, core::sync::atomic::Ordering::SeqCst);
        self.assets.fetch(group, entry)
    }
}

/// A server over `catalog` and `assets`, and the count of the assets fetched
/// from its provider.
fn counting_dependency_server(
    catalog: &str,
    assets: MemoryProvider,
) -> (AssetServer, Arc<core::sync::atomic::AtomicUsize>) {
    let fetched = Arc::new(core::sync::atomic::AtomicUsize::new(0));
    let mut server = AssetServer::new();
    server.register_loader(DepTextLoader);
    server.add_catalog(TomlCatalog::from_toml(catalog).unwrap());
    server.add_provider(CountingProvider {
        assets,
        fetched: Arc::clone(&fetched),
    });
    (server, fetched)
}

/// The assets fetched without a tick of the server, once `count` of them were
/// and those in flight had the time to follow.
fn fetched_without_a_tick(fetched: &core::sync::atomic::AtomicUsize, count: usize) -> usize {
    let deadline = std::time::Instant::now() + core::time::Duration::from_secs(5);
    while fetched.load(core::sync::atomic::Ordering::SeqCst) < count && std::time::Instant::now() < deadline {
        std::thread::sleep(core::time::Duration::from_millis(1));
    }
    std::thread::sleep(core::time::Duration::from_millis(50));
    fetched.load(core::sync::atomic::Ordering::SeqCst)
}

#[test]
fn the_dependencies_a_catalog_names_are_fetched_with_their_parent() {
    let [top, middle, leaf] = [AssetId::new(), AssetId::new(), AssetId::new()];
    let (catalog, assets) =
        make_dep_catalog(&[(top, "top", &[middle]), (middle, "middle", &[leaf]), (leaf, "leaf", &[])]);
    let (server, fetched) = counting_dependency_server(&catalog, assets);

    let _top = server.load::<TextAsset>(top);

    assert_eq!(
        fetched_without_a_tick(&fetched, 3),
        3,
        "the whole chain is fetched before the server's first tick"
    );
}

#[test]
fn a_dependency_behind_one_that_cannot_start_is_not_fetched_early() {
    let top = AssetId::new();
    let mut dependencies = [AssetId::new(), AssetId::new(), AssetId::new()];
    dependencies.sort_by_key(|id| id.to_string());
    let [first, unserved, last] = dependencies;
    let (catalog, _) = make_dep_catalog(&[
        (top, "top", &[last, unserved, first]),
        (first, "first", &[]),
        (unserved, "unserved", &[]),
        (last, "last", &[]),
    ]);
    let mut assets = MemoryProvider::new();
    assets.insert(top, b"top".to_vec());
    assets.insert(first, b"first".to_vec());
    assets.insert(last, b"last".to_vec());
    let (server, fetched) = counting_dependency_server(&catalog, assets);

    let handle = server.load::<TextAsset>(top);

    assert_eq!(
        fetched_without_a_tick(&fetched, 2),
        2,
        "the top asset and its first dependency"
    );
    assert!(server.get_untyped_handle(unserved).is_none());
    assert!(server.get_untyped_handle(last).is_none());
    let deadline = std::time::Instant::now() + core::time::Duration::from_secs(5);
    while handle.state() == AssetState::Loading {
        assert!(std::time::Instant::now() < deadline, "the top asset settles");
        server.process_dependencies();
        std::thread::sleep(core::time::Duration::from_millis(1));
    }
    assert_eq!(
        handle.error().map(|error| error.to_string()),
        Some(format!(
            "provider error: asset not found: no provider holds asset {unserved} in group group.bin"
        ))
    );
    assert!(server.get_untyped_handle(last).is_none());
}

#[test]
fn one_tick_completes_every_parked_asset_whose_dependencies_have_loaded() {
    let [top, middle, low, leaf] = [AssetId::new(), AssetId::new(), AssetId::new(), AssetId::new()];
    let (catalog, assets) = make_dep_catalog(&[
        (top, "top", &[]),
        (middle, "middle", &[]),
        (low, "low", &[]),
        (leaf, "leaf", &[]),
    ]);
    let (server, _) = counting_dependency_server(&catalog, assets);
    let leaf_handle = server.load_from_bytes::<TextAsset>(leaf, b"leaf");
    assert_eq!(leaf_handle.state(), AssetState::Loaded);
    let parked: Vec<_> = [(low, leaf), (middle, low), (top, middle)]
        .into_iter()
        .map(|(id, dependency)| server.load_from_bytes::<TextAsset>(id, format!("parked|{dependency}").as_bytes()))
        .collect();
    assert!(parked.iter().all(|handle| handle.state() == AssetState::Loading));

    server.process_dependencies();

    let states: Vec<_> = parked.iter().map(Handle::state).collect();
    assert_eq!(states, [AssetState::Loaded; 3]);
}

/// Tick the server until `handle` has left Loading, for at most a minute.
fn settle_with_ticks(server: &AssetServer, handle: &Handle<TextAsset>) {
    let deadline = std::time::Instant::now() + core::time::Duration::from_secs(60);
    while handle.state() == AssetState::Loading {
        assert!(std::time::Instant::now() < deadline, "the asset settles");
        server.process_dependencies();
        std::thread::sleep(core::time::Duration::from_millis(1));
    }
}

#[test]
fn a_chain_of_ten_thousand_dependencies_loads() {
    let ids: Vec<AssetId> = (0..10_000).map(|_| AssetId::new()).collect();
    let below: Vec<Vec<AssetId>> = (1..=ids.len()).map(|next| ids.get(next).copied().into_iter().collect()).collect();
    let entries: Vec<(AssetId, &str, &[AssetId])> =
        ids.iter().zip(&below).map(|(&id, below)| (id, "link", below.as_slice())).collect();
    let (catalog, assets) = make_dep_catalog(&entries);
    let (server, fetched) = counting_dependency_server(&catalog, assets);

    let top = server.load::<TextAsset>(ids[0]);

    let deadline = std::time::Instant::now() + core::time::Duration::from_secs(60);
    while fetched.load(core::sync::atomic::Ordering::SeqCst) < ids.len() {
        assert!(std::time::Instant::now() < deadline, "the whole chain is fetched without a tick");
        std::thread::sleep(core::time::Duration::from_millis(1));
    }
    settle_with_ticks(&server, &top);
    let states: Vec<_> = [ids[0], ids[ids.len() - 1]]
        .into_iter()
        .map(|id| server.get_untyped_handle(id).map(|handle| handle.state()))
        .collect();
    assert_eq!(states, [Some(AssetState::Loaded); 2]);
    assert_eq!(fetched.load(core::sync::atomic::Ordering::SeqCst), ids.len());
}

#[test]
fn every_asset_of_a_cycle_started_with_its_parent_reports_the_cycle() {
    let cycle = [AssetId::new(), AssetId::new(), AssetId::new()];
    let [first, second, third] = cycle;
    let (catalog, assets) =
        make_dep_catalog(&[(first, "first", &[second]), (second, "second", &[third]), (third, "third", &[first])]);
    let (server, fetched) = counting_dependency_server(&catalog, assets);

    let handle = server.load::<TextAsset>(first);

    assert_eq!(fetched_without_a_tick(&fetched, 3), 3, "each asset of the cycle is fetched once");
    settle_with_ticks(&server, &handle);
    for id in cycle {
        let error = server.get_untyped_handle(id).and_then(|handle| handle.error());
        assert_eq!(
            error.map(|error| error.to_string()),
            Some(format!("provider error: cyclic dependency detected for {id}"))
        );
    }
    assert_eq!(fetched_without_a_tick(&fetched, 3), 3);
}

#[test]
fn a_dependency_of_many_parents_is_fetched_once() {
    let top = AssetId::new();
    let shared = AssetId::new();
    let parents: Vec<AssetId> = (0..8).map(|_| AssetId::new()).collect();
    let mut entries: Vec<(AssetId, &str, &[AssetId])> = vec![(top, "top", &parents), (shared, "shared", &[])];
    let of_parent = [shared];
    entries.extend(parents.iter().map(|&parent| (parent, "parent", of_parent.as_slice())));
    let (catalog, assets) = make_dep_catalog(&entries);
    let (server, fetched) = counting_dependency_server(&catalog, assets);

    let handle = server.load::<TextAsset>(top);

    assert_eq!(fetched_without_a_tick(&fetched, 10), 10, "the top, its 8 parents and the one they share");
    settle_with_ticks(&server, &handle);
    assert_eq!(handle.state(), AssetState::Loaded);
    assert_eq!(fetched_without_a_tick(&fetched, 10), 10);
}

#[test]
fn dependencies_are_taken_in_the_order_of_their_text() {
    let mut ids: Vec<AssetId> = (0..256).map(|_| AssetId::new()).collect();
    ids.extend((0..=255u8).map(|byte| AssetId::from_uuid(uuid::Uuid::from_bytes([byte; 16]))));
    ids.extend((0..16).map(|at| {
        let mut bytes = [0x9a; 16];
        bytes[at] = 0x0f;
        AssetId::from_uuid(uuid::Uuid::from_bytes(bytes))
    }));
    ids.push(ids[0]);
    let mut by_text = ids.clone();
    by_text.sort_by_key(|id| id.to_string());
    by_text.dedup();

    crate::server::normalize_asset_ids(&mut ids);

    assert_eq!(ids, by_text);
}
