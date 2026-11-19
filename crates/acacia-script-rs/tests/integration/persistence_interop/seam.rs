//! `PersistenceSeam::local` against a real `PersistenceManager`: the entries reach the
//! store the world holds, keep its files, and report its failures.

use std::collections::BTreeMap;

use acacia_ecs::World;
use acacia_script_rs::{PersistenceError, PersistenceSeam, ScriptSeams, StoredSave};

use super::Store;
use crate::support::fixture;

fn metadata(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect()
}

#[test]
fn a_save_goes_through_the_world_store_and_back() {
    let store = Store::new(4);
    let seam = PersistenceSeam::local();
    let pairs = metadata(&[("chapter", "2"), ("playtime_seconds", "12.5")]);
    seam.write_save(&store.world, 1, b"tree", &pairs)
        .expect("writes");

    assert_eq!(seam.save_exists(&store.world, 1), Ok(true));
    let mut read = StoredSave::default();
    assert_eq!(seam.read_save(&store.world, 1, &mut read), Ok(true));
    assert_eq!(
        (read.data.as_slice(), &read.metadata),
        (&b"tree"[..], &pairs)
    );
    let document = store
        .manager()
        .read_save(1)
        .expect("reads")
        .expect("a save");
    assert_eq!(document.timestamp_unix_seconds, read.timestamp_unix_seconds);

    let mut slots = Vec::new();
    seam.list_saves(&store.world, &mut slots).expect("lists");
    assert_eq!(slots.len(), 1);
    assert_eq!(
        (
            slots[0].slot,
            slots[0].playtime_seconds,
            slots[0].thumbnail_path.as_deref()
        ),
        (1, Some(12.5), None)
    );

    seam.delete_save(&store.world, 1).expect("deletes");
    assert_eq!(seam.save_exists(&store.world, 1), Ok(false));
    assert_eq!(seam.read_save(&store.world, 1, &mut read), Ok(false));
    assert_eq!(read.data, b"tree", "an empty slot leaves the buffer alone");
}

#[test]
fn options_are_kept_per_type_id() {
    let store = Store::new(1);
    let seam = PersistenceSeam::local();
    seam.write_options(&store.world, 1, b"one").expect("writes");
    seam.write_options(&store.world, 2, b"two").expect("writes");

    let mut read = Vec::new();
    assert_eq!(seam.read_options(&store.world, 1, &mut read), Ok(true));
    assert_eq!(read, b"one");
    seam.reset_options(&store.world, 1).expect("resets");
    assert_eq!(seam.read_options(&store.world, 1, &mut read), Ok(false));
    assert_eq!(read, b"one", "a missing document leaves the buffer alone");
    assert_eq!(
        store.manager().read_options(2).expect("reads"),
        Some(b"two".to_vec())
    );
}

#[test]
fn the_csharp_written_slot_file_reads_with_its_metadata_and_tree() {
    let store = Store::new(1);
    store.place("saves/slot_0.bin", &fixture("storage/save.acsv"));

    let mut read = StoredSave::default();
    assert_eq!(
        PersistenceSeam::local().read_save(&store.world, 0, &mut read),
        Ok(true)
    );
    assert_eq!(read.timestamp_unix_seconds, 1_700_000_000);
    assert_eq!(
        read.metadata,
        metadata(&[("chapter", "2"), ("character", "Aría")])
    );
    assert_eq!(read.data, fixture("persistence/save.aval"));
}

#[test]
fn a_slot_outside_the_store_range_is_an_invalid_slot() {
    let store = Store::new(4);
    assert_eq!(
        PersistenceSeam::local().write_save(&store.world, 4, b"tree", &BTreeMap::new()),
        Err(PersistenceError::InvalidSlot {
            slot: 4,
            max_slots: 4
        })
    );
}

#[test]
fn a_store_failure_carries_the_store_message() {
    let store = Store::new(1);
    store.place("saves/slot_0.bin", b"junk");
    assert_eq!(
        PersistenceSeam::local().read_save(&store.world, 0, &mut StoredSave::default()),
        Err(PersistenceError::Storage(String::from(
            "invalid persistence data: persistence document has invalid magic"
        )))
    );
}

#[test]
fn a_world_without_a_store_is_not_configured() {
    let world = World::new();
    let seam = PersistenceSeam::local();
    assert_eq!(
        seam.save_exists(&world, 0),
        Err(PersistenceError::NotConfigured)
    );
    assert_eq!(
        seam.read_options(&world, 1, &mut Vec::new()),
        Err(PersistenceError::NotConfigured)
    );
}

#[test]
fn the_default_seams_reach_the_store_in_an_image_that_links_it() {
    let store = Store::new(1);
    let seams = ScriptSeams::default();
    assert_eq!(seams.persistence().save_exists(&store.world, 0), Ok(false));
}
