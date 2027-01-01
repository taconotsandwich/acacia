//! Each allocation keeps the footprint it was recorded with, whatever else is
//! recorded, released or replaced around it.

use acacia_core::AssetId;

use crate::{AssetServer, Bytes, BytesLoader};

fn bytes(payload: usize) -> u64 {
    (core::mem::size_of::<Bytes>() + payload) as u64
}

#[test]
fn every_asset_keeps_its_own_footprint_among_many() {
    let mut server = AssetServer::new();
    server.register_loader(BytesLoader);
    let ids: Vec<_> = (0..64).map(|_| AssetId::new()).collect();
    for (size, &id) in ids.iter().enumerate() {
        drop(server.load_from_bytes::<Bytes>(id, &vec![0; size]));
    }
    let footprint = |id| server.resident_footprint(id).map(crate::ResidentFootprint::bytes);
    for (size, &id) in ids.iter().enumerate() {
        assert_eq!(footprint(id), Some(bytes(size)));
    }

    // A reader keeps the old revision of the first asset recorded beside its
    // new one.
    let reader = server.get_handle::<Bytes>(ids[0]).unwrap().get().unwrap();
    server.perform_reload(ids[0], &[0; 500]).unwrap();
    for &id in ids.iter().skip(1).step_by(2) {
        assert!(server.release(id));
    }
    let late = AssetId::new();
    drop(server.load_from_bytes::<Bytes>(late, &[0; 900]));

    assert_eq!(footprint(ids[0]), Some(bytes(500)));
    assert_eq!(footprint(late), Some(bytes(900)));
    let kept: Vec<_> = (2..64).step_by(2).collect();
    for &size in &kept {
        assert_eq!(footprint(ids[size]), Some(bytes(size)));
    }
    for &id in ids.iter().skip(1).step_by(2) {
        assert_eq!(footprint(id), None);
    }
    let memory = server.resident_memory();
    assert_eq!(memory.retained_revisions.bytes(), bytes(0));
    assert_eq!(memory.retained_revisions.allocations, 1);

    drop(reader);
    server.update_eviction_pool();
    let installed: u64 = kept.iter().map(|&size| bytes(size)).sum::<u64>() + bytes(500) + bytes(900);
    assert_eq!(server.eviction_pool_bytes(), installed);
    assert_eq!(server.resident_memory().total_bytes(), installed);
}
