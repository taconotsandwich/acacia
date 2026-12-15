//! `ScriptCtx::save_system` and `ScriptCtx::options` on a real store: a script's
//! saves and options are the bytes the managed `SaveSystem` and `Options` write,
//! and the calls apply the managed rules for metadata, missing options, and
//! field resets.

use std::collections::BTreeMap;

use acacia_ecs::{Entity, World, WorldAccess};
use acacia_runtime::script_persistence_seam;
use acacia_script_rs::tree::{self, TreeObject};
use acacia_script_rs::{PersistenceError, PersistenceSeam, SaveMetadata, ScriptCtx, ScriptSeams};

use crate::golden::{GoldenOptions, GoldenSave, golden_options, golden_save, shared_quest_name};
use crate::{Store, fixture};

/// Run `body` inside a script context over `world` whose seams reach `persistence`.
fn in_script<R>(world: &World, persistence: PersistenceSeam, body: impl FnOnce(&ScriptCtx<'_>) -> R) -> R {
    let seams = ScriptSeams::default().with_persistence(persistence);
    let ctx = ScriptCtx::new(
        Entity::new(1, 1),
        0.016,
        0.02,
        0.0,
        WorldAccess::from_shared(world),
        &seams,
    );
    body(&ctx)
}

fn pairs(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
    entries
        .iter()
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect()
}

/// The metadata the managed suite stores with `storage/save.acsv`.
fn chapter_metadata() -> SaveMetadata {
    SaveMetadata {
        custom: pairs(&[("chapter", "2"), ("character", "Aría")]),
        ..SaveMetadata::default()
    }
}

#[test]
fn a_script_save_holds_the_tree_the_managed_save_system_writes() {
    let store = Store::new(4);
    in_script(&store.world, script_persistence_seam(), |ctx| {
        ctx.save_system()
            .write(0, &mut golden_save(), Some(&chapter_metadata()))
            .expect("writes");
    });
    let document = store.save_system().read_raw(0).expect("reads").expect("a save");
    assert_eq!(document.data, fixture("persistence/save.aval"));
    assert_eq!(document.metadata, chapter_metadata().custom);
}

#[test]
fn a_script_reads_the_csharp_written_slot() {
    let store = Store::new(4);
    store.place("saves/slot_0.bin", &fixture("storage/save.acsv"));
    in_script(&store.world, script_persistence_seam(), |ctx| {
        let result = ctx.save_system().read::<GoldenSave>(0).expect("reads");
        assert!(result.exists);
        let save = result.data.expect("a save");
        assert_eq!(
            (save.level.as_str(), save.facing.as_slice()),
            ("forest", &[0.0, 0.0, 0.0, 1.0][..])
        );
        assert_eq!(shared_quest_name(&save), "dragon");

        let slots = ctx.save_system().list_slots().expect("lists");
        let [slot] = &slots[..] else {
            panic!("one slot: {slots:?}");
        };
        assert_eq!(
            (slot.slot_index, slot.timestamp, &slot.custom_metadata),
            (0, 1_700_000_000, &chapter_metadata().custom)
        );
    });
}

#[test]
fn an_empty_slot_reads_as_missing_or_the_default() {
    let store = Store::new(4);
    in_script(&store.world, script_persistence_seam(), |ctx| {
        let saves = ctx.save_system();
        assert_eq!(saves.exists(2), Ok(false));
        let empty = saves.read::<GoldenSave>(2).expect("reads");
        assert!(!empty.exists);
        assert!(empty.data.is_none());
        let fallback: GoldenSave = saves.read_or_default(2).expect("reads");
        assert!(fallback.level.is_empty() && fallback.quests.is_empty());

        saves.write(2, &mut golden_save(), None).expect("writes");
        assert_eq!(saves.exists(2), Ok(true));
        let stored: GoldenSave = saves.read_or_default(2).expect("reads");
        assert_eq!(stored.level, "forest");

        saves.delete_slot(2).expect("deletes");
        assert_eq!(saves.exists(2), Ok(false));
    });
}

#[test]
fn play_time_and_thumbnail_are_stored_under_the_managed_keys() {
    let store = Store::new(4);
    let metadata = SaveMetadata {
        custom: pairs(&[("chapter", "3")]),
        playtime_seconds: Some(12.5),
        thumbnail_path: Some(String::from("shots/slot_1.png")),
    };
    in_script(&store.world, script_persistence_seam(), |ctx| {
        ctx.save_system()
            .write(1, &mut golden_save(), Some(&metadata))
            .expect("writes");
        let slots = ctx.save_system().list_slots().expect("lists");
        let [slot] = &slots[..] else {
            panic!("one slot: {slots:?}");
        };
        assert_eq!(slot.playtime_seconds, Some(12.5));
        assert_eq!(slot.thumbnail_path.as_deref(), Some("shots/slot_1.png"));
        assert_eq!(
            slot.custom_metadata,
            pairs(&[
                ("chapter", "3"),
                ("playtime_seconds", "12.5"),
                ("thumbnail_path", "shots/slot_1.png"),
            ])
        );
    });
}

#[test]
fn save_metadata_is_checked_as_the_managed_metadata_is() {
    let store = Store::new(4);
    let refused = [
        SaveMetadata {
            custom: pairs(&[(" ", "blank key")]),
            ..SaveMetadata::default()
        },
        SaveMetadata {
            playtime_seconds: Some(-1.0),
            ..SaveMetadata::default()
        },
        SaveMetadata {
            playtime_seconds: Some(f32::NAN),
            ..SaveMetadata::default()
        },
        SaveMetadata {
            thumbnail_path: Some(String::new()),
            ..SaveMetadata::default()
        },
    ];
    in_script(&store.world, script_persistence_seam(), |ctx| {
        for metadata in &refused {
            let result = ctx.save_system().write(0, &mut golden_save(), Some(metadata));
            assert!(
                matches!(result, Err(PersistenceError::InvalidArgument(_))),
                "{metadata:?}: {result:?}"
            );
        }
        assert_eq!(ctx.save_system().exists(0), Ok(false));
    });
}

#[test]
fn a_stored_key_the_type_does_not_have_fails_the_save_read_with_its_path() {
    let store = Store::new(4);
    in_script(&store.world, script_persistence_seam(), |ctx| {
        ctx.save_system().write(3, &mut golden_options(), None).expect("writes");
        let result = ctx.save_system().read::<GoldenSave>(3);
        let Err(error @ PersistenceError::Serialization { .. }) = &result else {
            panic!("a serialization error: {result:?}");
        };
        assert_eq!(error.to_string(), "masterVolume: unknown key.");
    });
}

#[test]
fn a_slot_outside_the_store_names_the_range() {
    let store = Store::new(4);
    in_script(&store.world, script_persistence_seam(), |ctx| {
        let result = ctx.save_system().write(9, &mut golden_save(), None);
        assert_eq!(
            result,
            Err(PersistenceError::InvalidSlot {
                slot_index: 9,
                max_save_slots: 4,
            })
        );
        assert_eq!(
            result.expect_err("refused").to_string(),
            "slot index 9 is outside configured range 0..4"
        );
    });
}

#[test]
fn script_options_hold_the_tree_the_managed_options_write() {
    let store = Store::new(4);
    in_script(&store.world, script_persistence_seam(), |ctx| {
        ctx.options().save(&mut golden_options()).expect("saves");
    });
    let stored = store.options().load_raw(GoldenOptions::TYPE_ID).expect("reads");
    assert_eq!(stored, Some(fixture("persistence/options.aval")));
}

#[test]
fn a_script_reads_the_csharp_written_options_file() {
    let store = Store::new(4);
    store.place("options.bin", &fixture("storage/options.acop"));
    in_script(&store.world, script_persistence_seam(), |ctx| {
        assert_eq!(ctx.options().get::<GoldenOptions>(), Ok(golden_options()));
    });
}

#[test]
fn missing_options_are_stored_as_the_defaults_on_first_read() {
    let store = Store::new(4);
    in_script(&store.world, script_persistence_seam(), |ctx| {
        assert_eq!(ctx.options().get::<GoldenOptions>(), Ok(GoldenOptions::default()));
    });
    let defaults = tree::write(&mut GoldenOptions::default()).expect("writes");
    let stored = store.options().load_raw(GoldenOptions::TYPE_ID).expect("reads");
    assert_eq!(stored, Some(defaults));
}

#[test]
fn reset_stores_the_defaults() {
    let store = Store::new(4);
    in_script(&store.world, script_persistence_seam(), |ctx| {
        let options = ctx.options();
        options.save(&mut golden_options()).expect("saves");
        assert_eq!(options.reset::<GoldenOptions>(), Ok(GoldenOptions::default()));
        assert_eq!(options.get::<GoldenOptions>(), Ok(GoldenOptions::default()));
    });
    let defaults = tree::write(&mut GoldenOptions::default()).expect("writes");
    let stored = store.options().load_raw(GoldenOptions::TYPE_ID).expect("reads");
    assert_eq!(stored, Some(defaults));
}

#[test]
fn reset_field_sets_one_stored_field_back_and_saves() {
    let store = Store::new(4);
    in_script(&store.world, script_persistence_seam(), |ctx| {
        ctx.options().save(&mut golden_options()).expect("saves");
        let updated = ctx.options().reset_field::<GoldenOptions>("quality").expect("resets");
        let expected = GoldenOptions {
            master_volume: 0.5,
            quality: String::from("high"),
        };
        assert_eq!(updated, expected);
        assert_eq!(ctx.options().get::<GoldenOptions>(), Ok(expected));
    });
}

#[test]
fn reset_field_takes_the_stored_key_of_a_field_the_type_stores() {
    let store = Store::new(4);
    in_script(&store.world, script_persistence_seam(), |ctx| {
        for field in ["master_volume", "volume", "  "] {
            let result = ctx.options().reset_field::<GoldenOptions>(field);
            assert!(
                matches!(result, Err(PersistenceError::InvalidArgument(_))),
                "{field}: {result:?}"
            );
        }
    });
    let stored = store.options().load_raw(GoldenOptions::TYPE_ID).expect("reads");
    assert_eq!(stored, None);
}

#[test]
fn a_stored_options_key_the_type_does_not_have_fails_strict() {
    let store = Store::new(4);
    let foreign = tree::write(&mut golden_save()).expect("writes");
    store
        .options()
        .save_raw(GoldenOptions::TYPE_ID, foreign)
        .expect("stores");
    in_script(&store.world, script_persistence_seam(), |ctx| {
        let result = ctx.options().get::<GoldenOptions>();
        let Err(error @ PersistenceError::Serialization { .. }) = &result else {
            panic!("a serialization error: {result:?}");
        };
        assert_eq!(error.to_string(), "built: unknown key.");
    });
}

#[test]
fn without_a_store_the_calls_say_why() {
    let world = World::new();
    for (persistence, why) in [
        (PersistenceSeam::unavailable(), PersistenceError::Unavailable),
        (script_persistence_seam(), PersistenceError::NotConfigured),
    ] {
        in_script(&world, persistence, |ctx| {
            assert_eq!(ctx.save_system().exists(0), Err(why.clone()));
            assert_eq!(ctx.save_system().list_slots(), Err(why.clone()));
            assert_eq!(ctx.options().get::<GoldenOptions>(), Err(why.clone()));
        });
    }
}
