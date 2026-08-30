// The server's maps are independent locks, and its methods re-enter each other
// while holding a lookup result -- `update_eviction_pool` walks the handles and
// asks `priority_for_eviction` about each one, `load` reads `load_records`
// while deciding what to do with a handle it just found. On the sharded
// registry those crossings are safe because the maps never contend; on the
// locked one they are safe because `registry::AssetMap` hands back owned
// values and holds nothing across a return.
//
// These tests drive those crossings from several threads at once. They are
// here rather than in `tests/registry` because the shim in isolation cannot
// show a lock-ordering mistake between two different maps -- only the server
// can. A regression shows up as a hung test, so run them under a timeout.

#[test]
fn concurrent_loads_of_one_id_produce_a_single_handle() {
    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    let server = std::sync::Arc::new(server);

    let id = AssetId::new();
    let threads: Vec<_> = (0..8)
        .map(|_| {
            let server = std::sync::Arc::clone(&server);
            std::thread::spawn(move || server.load_from_bytes::<TextAsset>(id, b"hello").id())
        })
        .collect();

    for thread in threads {
        assert_eq!(thread.join().expect("load thread panicked"), id);
    }
    assert_eq!(server.resident_count_by_type_name("TextAsset"), 1);
}

#[test]
fn concurrent_loads_of_distinct_ids_all_land() {
    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    let server = std::sync::Arc::new(server);

    let ids: Vec<AssetId> = (0..32).map(|_| AssetId::new()).collect();
    let threads: Vec<_> = ids
        .chunks(4)
        .map(|chunk| {
            let server = std::sync::Arc::clone(&server);
            let chunk = chunk.to_vec();
            std::thread::spawn(move || {
                for id in chunk {
                    server.load_from_bytes::<TextAsset>(id, b"hello");
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().expect("load thread panicked");
    }

    assert_eq!(server.resident_count_by_type_name("TextAsset"), 32);
    for id in ids {
        assert!(server.get_handle::<TextAsset>(id).is_some());
    }
}

#[test]
fn the_eviction_walk_runs_against_concurrent_loads_and_priority_writes() {
    // `update_eviction_pool` iterates `handles` and calls back into the server
    // for each entry; the other threads insert into `handles` and write
    // `priorities` underneath it. A borrowed iterator or a shared lock across
    // the two maps deadlocks here.
    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    let server = std::sync::Arc::new(server);

    let ids: Vec<AssetId> = (0..16).map(|_| AssetId::new()).collect();
    for id in &ids {
        server.load_from_bytes::<TextAsset>(*id, b"hello");
    }

    let loader = {
        let server = std::sync::Arc::clone(&server);
        std::thread::spawn(move || {
            for _ in 0..64 {
                server.load_from_bytes::<TextAsset>(AssetId::new(), b"hello");
            }
        })
    };
    let prioritizer = {
        let server = std::sync::Arc::clone(&server);
        let ids = ids.clone();
        std::thread::spawn(move || {
            for _ in 0..64 {
                for id in &ids {
                    server.set_priority(*id, crate::eviction::PriorityTier::High);
                    let _ = server.priority(*id);
                }
            }
        })
    };
    let walker = {
        let server = std::sync::Arc::clone(&server);
        std::thread::spawn(move || {
            for _ in 0..64 {
                server.update_eviction_pool();
            }
        })
    };

    loader.join().expect("loader thread panicked");
    prioritizer.join().expect("priority thread panicked");
    walker.join().expect("eviction walk panicked");

    server.update_eviction_pool();
    for id in ids {
        assert_eq!(server.priority(id), crate::eviction::PriorityTier::High);
    }
}

#[test]
fn events_from_concurrent_loads_all_reach_one_drain() {
    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    let server = std::sync::Arc::new(server);

    let threads: Vec<_> = (0..4)
        .map(|_| {
            let server = std::sync::Arc::clone(&server);
            std::thread::spawn(move || {
                for _ in 0..16 {
                    server.load_from_bytes::<TextAsset>(AssetId::new(), b"hello");
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().expect("load thread panicked");
    }

    let events = server.drain_events();
    assert_eq!(events.len(), 64);
    assert!(events
        .iter()
        .all(|event| matches!(event, AssetEvent::Loaded { .. })));
}
