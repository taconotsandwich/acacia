use crate::{
    AssetServer, Bytes, BytesLoader, PriorityTier, ResidentFootprint, ResidentMemory, ResidentMemorySnapshot, Text,
    TextLoader,
};
use acacia_core::AssetId;

#[test]
fn unknown_allocations_count_every_residency_class() {
    let unknown = |count| ResidentMemory {
        unknown_allocations: count,
        allocations: count,
        ..ResidentMemory::default()
    };
    let snapshot = ResidentMemorySnapshot {
        referenced: unknown(1),
        unreferenced: unknown(2),
        pinned: unknown(4),
        retained_revisions: unknown(8),
    };
    assert_eq!(snapshot.unknown_allocations(), 15);
    assert_eq!(snapshot.total_bytes(), 0);
}

#[test]
fn shared_handles_and_direct_readers_count_one_allocation() {
    let mut server = AssetServer::new();
    server.register_loader(BytesLoader);
    let id = AssetId::new();
    let first = server.load_from_bytes::<Bytes>(id, &[7; 128]);
    let second = server.load_from_bytes::<Bytes>(id, &[9; 999]);
    let bytes = (core::mem::size_of::<Bytes>() + 128) as u64;
    assert_eq!(server.resident_footprint(id), Some(ResidentFootprint::Measured(bytes)));
    assert_eq!(server.resident_memory().referenced.measured_bytes, bytes);
    assert_eq!(server.resident_memory().referenced.allocations, 1);
    let reader = first.get().unwrap();
    drop((first, second));
    assert_eq!(server.resident_memory().referenced.measured_bytes, bytes);
    drop(reader);
    assert_eq!(server.resident_memory().unreferenced.measured_bytes, bytes);
    server.set_priority(id, PriorityTier::Critical);
    assert_eq!(server.resident_memory().pinned.measured_bytes, bytes);
}

#[test]
fn retained_revisions_survive_reload_missing_and_registry_release() {
    let mut server = AssetServer::new();
    server.register_loader(BytesLoader);
    let id = AssetId::new();
    let handle = server.load_from_bytes::<Bytes>(id, &[1; 128]);
    let old = handle.get().unwrap();
    let size = core::mem::size_of::<Bytes>() as u64;
    server.perform_reload(id, &[2; 256]).unwrap();
    let snapshot = server.resident_memory();
    assert_eq!(snapshot.retained_revisions.measured_bytes, size + 128);
    assert_eq!(snapshot.referenced.measured_bytes, size + 256);
    assert_eq!(snapshot.total_bytes(), size * 2 + 384);
    drop(old);
    assert_eq!(server.resident_memory().total_bytes(), size + 256);
    let current = handle.get().unwrap();
    server.mark_missing(id);
    assert_eq!(server.resident_footprint(id), None);
    assert_eq!(server.resident_memory().retained_revisions.measured_bytes, size + 256);
    drop(current);
    assert_eq!(server.resident_memory().total_bytes(), 0);

    let id = AssetId::new();
    let handle = server.load_from_bytes::<Bytes>(id, &[3; 64]);
    assert!(server.release(id));
    assert_eq!(server.resident_memory().retained_revisions.measured_bytes, size + 64);
    drop(handle);
    assert_eq!(server.resident_memory().total_bytes(), 0);
}

#[test]
fn failed_load_and_reload_do_not_publish_or_replace_allocations() {
    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    let id = AssetId::new();
    let failed = server.load_from_bytes::<Text>(id, &[255]);
    assert!(failed.get().is_none());
    assert_eq!(server.resident_memory().total_bytes(), 0);
    let id = AssetId::new();
    let handle = server.load_from_bytes::<Text>(id, b"still valid");
    let before = server.resident_memory();
    assert!(server.perform_reload(id, &[255]).is_err());
    assert_eq!(server.resident_memory(), before);
    assert_eq!(handle.get().unwrap().text, "still valid");
}

#[test]
fn unspecified_external_replacement_is_unknown_not_zero_measured() {
    let mut server = AssetServer::new();
    server.register_loader(BytesLoader);
    let id = AssetId::new();
    let handle = server.load_from_bytes::<Bytes>(id, &[1; 8]);
    assert!(handle.reload_with(Bytes { bytes: vec![2; 99] }));
    assert_eq!(server.resident_footprint(id), Some(ResidentFootprint::Unknown));
    assert_eq!(server.resident_memory().unknown_allocations(), 1);
    assert_eq!(server.resident_memory().referenced.measured_bytes, 0);
}

#[test]
fn declared_and_serialized_estimates_are_distinct() {
    use crate::{AssetError, AssetLoader, LoadContext};
    struct Estimated;
    impl acacia_core::Resource for Estimated {}
    impl acacia_core::Asset for Estimated {
        const TYPE_NAME: &'static str = "test.estimated";
    }
    struct EstimatedLoader;
    impl AssetLoader for EstimatedLoader {
        type Asset = Estimated;
        fn load(&self, _: &[u8], _: &mut LoadContext) -> Result<Estimated, AssetError> {
            Ok(Estimated)
        }
        fn extensions(&self) -> &[&str] {
            &[]
        }
    }
    struct DeclaredLoader;
    impl AssetLoader for DeclaredLoader {
        type Asset = Bytes;
        fn load(&self, bytes: &[u8], _: &mut LoadContext) -> Result<Bytes, AssetError> {
            Ok(Bytes { bytes: bytes.to_vec() })
        }
        fn extensions(&self) -> &[&str] {
            &[]
        }
        fn resident_footprint(&self, _: &Bytes) -> ResidentFootprint {
            ResidentFootprint::Declared(4096)
        }
    }
    let mut server = AssetServer::new();
    server.register_loader(EstimatedLoader);
    server.register_loader(DeclaredLoader);
    let a = server.load_from_bytes::<Estimated>(AssetId::new(), &[0; 27]);
    let b = server.load_from_bytes::<Bytes>(AssetId::new(), &[0; 17]);
    let snapshot = server.resident_memory();
    assert_eq!(snapshot.referenced.estimated_bytes, 27);
    assert_eq!(snapshot.referenced.declared_bytes, 4096);
    assert_eq!(snapshot.referenced.measured_bytes, 0);
    assert_eq!(snapshot.referenced.allocations, 2);
    drop((a, b));
}
