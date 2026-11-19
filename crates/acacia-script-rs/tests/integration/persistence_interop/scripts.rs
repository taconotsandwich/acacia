//! `ScriptCtx::saves` and `ScriptCtx::options` on a real store: a script's saves and options
//! are the bytes the managed `SaveSystem` and `Options` write, and the calls apply the managed
//! rules for metadata, missing options and field resets.

use std::collections::BTreeMap;

use acacia_ecs::{Entity, World, WorldAccess};
use acacia_script_rs::tree::{self, TreeObject};
use acacia_script_rs::{
    PersistenceError, PersistenceSeam, SaveMetadata, ScriptCtx, ScriptSeams, StoreError,
};
use glam::Quat;

use super::Store;
use crate::golden::{GoldenOptions, GoldenSave, golden_options, golden_save, shared_quest_name};
use crate::support::fixture;

/// Run `body` inside a script context over `world` whose seams reach `persistence`.
fn in_script<R>(
    world: &World,
    persistence: PersistenceSeam,
    body: impl FnOnce(&ScriptCtx<'_>) -> R,
) -> R {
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
    in_script(&store.world, PersistenceSeam::local(), |ctx| {
        ctx.saves()
            .write(0, &mut golden_save(), &chapter_metadata())
            .expect("writes");
    });
    let document = store
        .manager()
        .read_save(0)
        .expect("reads")
        .expect("a save");
    assert_eq!(document.data, fixture("persistence/save.aval"));
    assert_eq!(document.metadata, chapter_metadata().custom);
}

#[test]
fn a_script_reads_the_csharp_written_slot() {
    let store = Store::new(4);
    store.place("saves/slot_0.bin", &fixture("storage/save.acsv"));
    in_script(&store.world, PersistenceSeam::local(), |ctx| {
        let save: GoldenSave = ctx.saves().read(0).expect("reads").expect("a save");
        assert_eq!(
            (save.level.as_str(), save.facing),
            ("forest", Quat::IDENTITY)
        );
        assert_eq!(shared_quest_name(&save), "dragon");

        let slots = ctx.saves().list().expect("lists");
        let [slot] = &slots[..] else {
            panic!("one slot: {slots:?}");
        };
        assert_eq!(
            (slot.slot, slot.timestamp_unix_seconds, &slot.metadata),
            (0, 1_700_000_000, &chapter_metadata().custom)
        );
    });
}

#[test]
fn an_empty_slot_reads_as_none_or_the_default() {
    let store = Store::new(4);
    in_script(&store.world, PersistenceSeam::local(), |ctx| {
        let saves = ctx.saves();
        assert_eq!(saves.exists(2), Ok(false));
        assert!(saves.read::<GoldenSave>(2).expect("reads").is_none());
        let fallback: GoldenSave = saves.read_or_default(2).expect("reads");
        assert!(fallback.level.is_empty() && fallback.quests.is_empty());

        saves
            .write(2, &mut golden_save(), &SaveMetadata::default())
            .expect("writes");
        assert_eq!(saves.exists(2), Ok(true));
        let stored: GoldenSave = saves.read_or_default(2).expect("reads");
        assert_eq!(stored.level, "forest");

        saves.delete(2).expect("deletes");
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
    in_script(&store.world, PersistenceSeam::local(), |ctx| {
        ctx.saves()
            .write(1, &mut golden_save(), &metadata)
            .expect("writes");
        let slots = ctx.saves().list().expect("lists");
        let [slot] = &slots[..] else {
            panic!("one slot: {slots:?}");
        };
        assert_eq!(slot.playtime_seconds, Some(12.5));
        assert_eq!(slot.thumbnail_path.as_deref(), Some("shots/slot_1.png"));
        assert_eq!(
            slot.metadata,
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
    in_script(&store.world, PersistenceSeam::local(), |ctx| {
        for metadata in &refused {
            let result = ctx.saves().write(0, &mut golden_save(), metadata);
            assert!(
                matches!(result, Err(StoreError::InvalidArgument(_))),
                "{metadata:?}: {result:?}"
            );
        }
        assert_eq!(ctx.saves().exists(0), Ok(false));
    });
}

#[test]
fn a_stored_key_the_type_does_not_have_fails_the_save_read_with_its_path() {
    let store = Store::new(4);
    in_script(&store.world, PersistenceSeam::local(), |ctx| {
        ctx.saves()
            .write(3, &mut golden_options(), &SaveMetadata::default())
            .expect("writes");
        let result = ctx.saves().read::<GoldenSave>(3);
        let Err(StoreError::Tree(error)) = &result else {
            panic!("a tree error: {result:?}");
        };
        assert_eq!(error.to_string(), "masterVolume: unknown key.");
    });
}

#[test]
fn a_slot_outside_the_store_names_the_range() {
    let store = Store::new(4);
    in_script(&store.world, PersistenceSeam::local(), |ctx| {
        let result = ctx
            .saves()
            .write(9, &mut golden_save(), &SaveMetadata::default());
        assert_eq!(
            result,
            Err(StoreError::Persistence(PersistenceError::InvalidSlot {
                slot: 9,
                max_slots: 4,
            }))
        );
        assert_eq!(
            result.expect_err("refused").to_string(),
            "save slot 9 is outside the store's 4 slots"
        );
    });
}

#[test]
fn script_options_hold_the_tree_the_managed_options_write() {
    let store = Store::new(4);
    in_script(&store.world, PersistenceSeam::local(), |ctx| {
        ctx.options().save(&mut golden_options()).expect("saves");
    });
    let stored = store
        .manager()
        .read_options(GoldenOptions::TYPE_ID)
        .expect("reads");
    assert_eq!(stored, Some(fixture("persistence/options.aval")));
}

#[test]
fn a_script_reads_the_csharp_written_options_file() {
    let store = Store::new(4);
    store.place("options.bin", &fixture("storage/options.acop"));
    in_script(&store.world, PersistenceSeam::local(), |ctx| {
        assert_eq!(ctx.options().get::<GoldenOptions>(), Ok(golden_options()));
    });
}

#[test]
fn missing_options_are_stored_as_the_defaults_on_first_read() {
    let store = Store::new(4);
    in_script(&store.world, PersistenceSeam::local(), |ctx| {
        assert_eq!(
            ctx.options().get::<GoldenOptions>(),
            Ok(GoldenOptions::default())
        );
    });
    let defaults = tree::write(&mut GoldenOptions::default()).expect("writes");
    let stored = store
        .manager()
        .read_options(GoldenOptions::TYPE_ID)
        .expect("reads");
    assert_eq!(stored, Some(defaults));
}

#[test]
fn reset_stores_the_defaults() {
    let store = Store::new(4);
    in_script(&store.world, PersistenceSeam::local(), |ctx| {
        let options = ctx.options();
        options.save(&mut golden_options()).expect("saves");
        assert_eq!(
            options.reset::<GoldenOptions>(),
            Ok(GoldenOptions::default())
        );
        assert_eq!(options.get::<GoldenOptions>(), Ok(GoldenOptions::default()));
    });
    let defaults = tree::write(&mut GoldenOptions::default()).expect("writes");
    let stored = store
        .manager()
        .read_options(GoldenOptions::TYPE_ID)
        .expect("reads");
    assert_eq!(stored, Some(defaults));
}

#[test]
fn reset_field_sets_one_stored_field_back_and_saves() {
    let store = Store::new(4);
    in_script(&store.world, PersistenceSeam::local(), |ctx| {
        let mut options = golden_options();
        ctx.options()
            .reset_field(&mut options, "quality")
            .expect("resets");
        let expected = GoldenOptions {
            master_volume: 0.5,
            quality: String::from("high"),
        };
        assert_eq!(options, expected);
        assert_eq!(ctx.options().get::<GoldenOptions>(), Ok(expected));
    });
}

#[test]
fn reset_field_takes_the_stored_key_of_a_field_the_type_stores() {
    let store = Store::new(4);
    in_script(&store.world, PersistenceSeam::local(), |ctx| {
        let mut options = golden_options();
        for field in ["master_volume", "volume", "  "] {
            let result = ctx.options().reset_field(&mut options, field);
            assert!(
                matches!(result, Err(StoreError::InvalidArgument(_))),
                "{field}: {result:?}"
            );
        }
        assert_eq!(options, golden_options());
    });
    let stored = store
        .manager()
        .read_options(GoldenOptions::TYPE_ID)
        .expect("reads");
    assert_eq!(stored, None);
}

#[test]
fn a_stored_options_key_the_type_does_not_have_fails_strict() {
    let store = Store::new(4);
    let foreign = tree::write(&mut golden_save()).expect("writes");
    store
        .manager()
        .write_options(GoldenOptions::TYPE_ID, foreign)
        .expect("stores");
    in_script(&store.world, PersistenceSeam::local(), |ctx| {
        let result = ctx.options().get::<GoldenOptions>();
        let Err(StoreError::Tree(error)) = &result else {
            panic!("a tree error: {result:?}");
        };
        assert_eq!(error.to_string(), "built: unknown key.");
    });
}

#[test]
fn without_a_store_the_calls_say_why() {
    let world = World::new();
    for (persistence, why) in [
        (
            PersistenceSeam::unavailable(),
            PersistenceError::Unavailable,
        ),
        (PersistenceSeam::local(), PersistenceError::NotConfigured),
    ] {
        let refused = StoreError::Persistence(why);
        in_script(&world, persistence, |ctx| {
            assert_eq!(ctx.saves().exists(0), Err(refused.clone()));
            assert_eq!(ctx.saves().list(), Err(refused.clone()));
            assert_eq!(ctx.options().get::<GoldenOptions>(), Err(refused.clone()));
        });
    }
}
