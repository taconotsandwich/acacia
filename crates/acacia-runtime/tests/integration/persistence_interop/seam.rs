//! The runtime's registered `PersistenceSeam` against real `SaveSystem` and
//! `Options` resources: the store it finds is the one the world holds, keeps
//! its files, and reports its failures.

use std::collections::BTreeMap;

use acacia_ecs::World;
use acacia_runtime::{register_script_persistence_seam, script_persistence_seam};
use acacia_script_host::{ctx::PersistenceError, ctx::SavePayload, ctx::ScriptSeams};

use super::{Store, fixture};

fn metadata(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect()
}

#[test]
fn a_save_goes_through_the_world_store_and_back() {
    let store = Store::new(4);
    let seam_store = script_persistence_seam().store(&store.world).expect("a store");
    let pairs = metadata(&[("chapter", "2"), ("playtime_seconds", "12.5")]);
    seam_store
        .write_save(
            "slot_1",
            SavePayload {
                data: b"tree".to_vec(),
                data_version: 5,
                metadata: pairs.clone(),
                thumbnail: None,
            },
        )
        .expect("writes");

    assert_eq!(seam_store.save_exists("slot_1"), Ok(true));
    let read = seam_store.read_save("slot_1").expect("reads").expect("a save");
    assert_eq!(
        (read.data.as_slice(), read.data_version, &read.metadata),
        (&b"tree"[..], 5, &pairs)
    );
    let document = store.save_system().read_raw("slot_1").expect("reads").expect("a save");
    assert_eq!(document.timestamp_unix_seconds, read.timestamp_unix_seconds);

    let slots = seam_store.list_slots().expect("lists");
    assert_eq!(slots.len(), 1);
    assert_eq!(
        (
            slots[0].name.as_str(),
            slots[0].data_version,
            slots[0].playtime_seconds,
            &slots[0].thumbnail
        ),
        ("slot_1", 5, Some(12.5), &None)
    );

    seam_store.delete_slot("slot_1").expect("deletes");
    assert_eq!(seam_store.save_exists("slot_1"), Ok(false));
    assert_eq!(seam_store.read_save("slot_1"), Ok(None));
}

#[test]
fn options_are_kept_per_type_id() {
    let store = Store::new(1);
    let seam_store = script_persistence_seam().store(&store.world).expect("a store");
    drop(seam_store.save_options(1, b"one".to_vec()).expect("writes"));
    drop(seam_store.save_options(2, b"two".to_vec()).expect("writes"));

    assert_eq!(seam_store.load_options(1), Ok(Some(b"one".to_vec())));
    assert_eq!(seam_store.load_options(3), Ok(None));

    let on_disk = store.options_on_disk();
    assert_eq!(on_disk.load_raw(1).expect("reads"), Some(b"one".to_vec()));
    assert_eq!(on_disk.load_raw(2).expect("reads"), Some(b"two".to_vec()));
}

#[test]
fn the_csharp_written_slot_file_reads_with_its_metadata_and_tree() {
    let store = Store::new(1);
    store.place("saves/slot_0.bin", &fixture("storage/save.acsv"));

    let seam_store = script_persistence_seam().store(&store.world).expect("a store");
    let read = seam_store.read_save("slot_0").expect("reads").expect("a save");
    assert_eq!(read.timestamp_unix_seconds, 1_700_000_000);
    assert_eq!(read.metadata, metadata(&[("chapter", "2"), ("character", "Aría")]));
    assert_eq!(read.data, fixture("persistence/save.aval"));
}

#[test]
fn a_slot_past_the_store_limit_is_refused() {
    let store = Store::new(1);
    let seam_store = script_persistence_seam().store(&store.world).expect("a store");
    seam_store.write_save("first", SavePayload::default()).expect("writes");
    assert_eq!(
        seam_store.write_save("second", SavePayload::default()),
        Err(PersistenceError::SlotLimitReached { max_save_slots: 1 })
    );
}

#[test]
fn a_store_failure_carries_the_store_message() {
    let store = Store::new(1);
    store.place("saves/slot_0.bin", b"junk");
    let seam_store = script_persistence_seam().store(&store.world).expect("a store");
    assert_eq!(
        seam_store.read_save("slot_0"),
        Err(PersistenceError::InvalidData(String::from(
            "persistence document has invalid magic"
        )))
    );
}

#[test]
fn a_world_without_a_store_is_not_configured() {
    let world = World::new();
    assert!(matches!(
        script_persistence_seam().store(&world),
        Err(PersistenceError::NotConfigured)
    ));
}

#[test]
fn a_world_missing_any_store_resource_is_not_configured() {
    let store = Store::new(1);
    let saves = store.save_system();
    for missing in 0..3 {
        let mut world = World::new();
        if missing != 0 {
            world.insert_resource(saves.clone());
        }
        if missing != 1 {
            world.insert_resource(saves.options());
        }
        if missing != 2 {
            world.insert_resource(saves.persistence_registry());
        }
        assert!(
            matches!(
                script_persistence_seam().store(&world),
                Err(PersistenceError::NotConfigured)
            ),
            "resource {missing} missing"
        );
    }
}

#[test]
fn registered_default_seams_reach_the_store() {
    register_script_persistence_seam();
    let store = Store::new(1);
    let seams = ScriptSeams::default();
    let seam_store = seams.persistence().store(&store.world).expect("a store");
    assert_eq!(seam_store.save_exists("slot_0"), Ok(false));
}
