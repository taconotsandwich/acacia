//! `ScriptCtx::save_system` and `ScriptCtx::options` on a real store: a script's
//! saves and options are the bytes the managed `SaveSystem` and `Options` write,
//! and the calls apply the managed rules for metadata, missing options, and
//! field resets.

use std::collections::BTreeMap;

use acacia_ecs::{Entity, World, WorldAccess};
use acacia_runtime::script_persistence_seam;
use acacia_script_host::{
    ctx::PersistenceError, ctx::PersistenceSeam, ctx::SaveMetadata, ctx::SaveThumbnail, ctx::ScriptCtx,
    ctx::ScriptSeams,
};
use acacia_tree::TreeObject;

use super::golden::{GoldenOptions, GoldenSave, golden_options, golden_save, shared_quest_name};
use super::{Store, fixture};

/// Run `body` inside a script context over `world` whose seams reach `persistence`.
fn in_script<R>(world: &World, persistence: PersistenceSeam, body: impl FnOnce(&ScriptCtx<'_>) -> R) -> R {
    let seams = ScriptSeams::default().with_persistence(persistence);
    let ctx = acacia_script_host::engine::new_script_ctx(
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
            .write("slot_0", &mut golden_save(), Some(&chapter_metadata()))
            .expect("writes");
    });
    let document = store.save_system().read_raw("slot_0").expect("reads").expect("a save");
    assert_eq!(document.data, fixture("persistence/save.aval"));
    assert_eq!(document.metadata, chapter_metadata().custom);
}

#[test]
fn a_script_reads_the_csharp_written_slot() {
    let store = Store::new(4);
    store.place("saves/slot_0.bin", &fixture("storage/save.acsv"));
    in_script(&store.world, script_persistence_seam(), |ctx| {
        let result = ctx.save_system().read::<GoldenSave>("slot_0").expect("reads");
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
            (slot.name.as_str(), slot.timestamp, &slot.custom_metadata),
            ("slot_0", 1_700_000_000, &chapter_metadata().custom)
        );
        let thumbnail = slot.thumbnail.as_ref().expect("the fixture's thumbnail");
        assert_eq!((thumbnail.width(), thumbnail.height()), (2, 1));
    });
}

#[test]
fn an_empty_slot_reads_as_missing_or_the_default() {
    let store = Store::new(4);
    in_script(&store.world, script_persistence_seam(), |ctx| {
        let saves = ctx.save_system();
        assert_eq!(saves.exists("slot_2"), Ok(false));
        let empty = saves.read::<GoldenSave>("slot_2").expect("reads");
        assert!(!empty.exists);
        assert!(empty.data.is_none());
        let fallback: GoldenSave = saves.read_or_default("slot_2").expect("reads");
        assert!(fallback.level.is_empty() && fallback.quests.is_empty());

        saves.write("slot_2", &mut golden_save(), None).expect("writes");
        assert_eq!(saves.exists("slot_2"), Ok(true));
        let stored: GoldenSave = saves.read_or_default("slot_2").expect("reads");
        assert_eq!(stored.level, "forest");

        saves.delete_slot("slot_2").expect("deletes");
        assert_eq!(saves.exists("slot_2"), Ok(false));
    });
}

#[test]
fn play_time_is_stored_under_the_managed_key_and_the_thumbnail_in_the_slot() {
    let store = Store::new(4);
    let thumbnail = SaveThumbnail::new(1, 2, vec![1, 2, 3, 4, 5, 6, 7, 8]).expect("a thumbnail");
    let metadata = SaveMetadata {
        custom: pairs(&[("chapter", "3")]),
        playtime_seconds: Some(12.5),
        thumbnail: Some(thumbnail.clone()),
    };
    in_script(&store.world, script_persistence_seam(), |ctx| {
        ctx.save_system()
            .write("slot_1", &mut golden_save(), Some(&metadata))
            .expect("writes");
        let slots = ctx.save_system().list_slots().expect("lists");
        let [slot] = &slots[..] else {
            panic!("one slot: {slots:?}");
        };
        assert_eq!(slot.playtime_seconds, Some(12.5));
        assert_eq!(slot.thumbnail, Some(thumbnail));
        assert_eq!(
            slot.custom_metadata,
            pairs(&[("chapter", "3"), ("playtime_seconds", "12.5")])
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
    ];
    in_script(&store.world, script_persistence_seam(), |ctx| {
        for metadata in &refused {
            let result = ctx.save_system().write("slot_0", &mut golden_save(), Some(metadata));
            assert!(
                matches!(result, Err(PersistenceError::InvalidArgument(_))),
                "{metadata:?}: {result:?}"
            );
        }
        assert_eq!(ctx.save_system().exists("slot_0"), Ok(false));
    });
}

#[test]
fn a_stored_key_the_type_does_not_have_fails_the_save_read_with_its_path() {
    let store = Store::new(4);
    in_script(&store.world, script_persistence_seam(), |ctx| {
        ctx.save_system()
            .write("slot_3", &mut golden_options(), None)
            .expect("writes");
        let result = ctx.save_system().read::<GoldenSave>("slot_3");
        let Err(error @ PersistenceError::Serialization { .. }) = &result else {
            panic!("a serialization error: {result:?}");
        };
        assert_eq!(error.to_string(), "master_volume: unknown key.");
    });
}

#[test]
fn a_bad_slot_name_and_a_slot_past_the_limit_say_why() {
    let store = Store::new(1);
    in_script(&store.world, script_persistence_seam(), |ctx| {
        let saves = ctx.save_system();
        let result = saves.write("Slot 9", &mut golden_save(), None);
        assert_eq!(result, Err(PersistenceError::InvalidSlotName("Slot 9".to_owned())));

        saves.write("first", &mut golden_save(), None).expect("writes");
        let result = saves.write("second", &mut golden_save(), None);
        assert_eq!(result, Err(PersistenceError::SlotLimitReached { max_save_slots: 1 }));
        assert_eq!(
            result.expect_err("refused").to_string(),
            "the store already keeps its 1 save slots"
        );
    });
}

#[test]
fn script_options_hold_the_tree_the_managed_options_write() {
    let store = Store::new(4);
    in_script(&store.world, script_persistence_seam(), |ctx| {
        let write = ctx.options().save(&mut golden_options()).expect("starts the write");
        store.finish(write).expect("writes");
    });
    let stored = store.options_on_disk().load_raw(GoldenOptions::TYPE_ID).expect("reads");
    assert_eq!(stored, Some(fixture("persistence/options.aval")));
}

#[test]
fn a_script_reads_the_csharp_written_options_file() {
    let store = Store::holding(4, &[("options.bin", &fixture("storage/options.acop"))]);
    in_script(&store.world, script_persistence_seam(), |ctx| {
        assert_eq!(ctx.options().get::<GoldenOptions>(), Ok(golden_options()));
    });
}

#[test]
fn reading_options_never_saved_returns_the_defaults_and_stores_nothing() {
    let store = Store::new(4);
    in_script(&store.world, script_persistence_seam(), |ctx| {
        assert_eq!(ctx.options().get::<GoldenOptions>(), Ok(GoldenOptions::default()));
    });
    let stored = store.options_on_disk().load_raw(GoldenOptions::TYPE_ID).expect("reads");
    assert_eq!(stored, None);
    assert!(!store.dir.path().join("options.bin").exists());
}

#[test]
fn reset_stores_the_defaults() {
    let store = Store::new(4);
    in_script(&store.world, script_persistence_seam(), |ctx| {
        let options = ctx.options();
        options.save(&mut golden_options()).expect("saves");
        let write = options.reset::<GoldenOptions>().expect("resets");
        assert_eq!(options.get::<GoldenOptions>(), Ok(GoldenOptions::default()));
        store.finish(write).expect("writes");
    });
    let defaults = acacia_tree::write(&mut GoldenOptions::default()).expect("writes");
    let stored = store.options_on_disk().load_raw(GoldenOptions::TYPE_ID).expect("reads");
    assert_eq!(stored, Some(defaults));
}

#[test]
fn reset_field_sets_one_stored_field_back_and_saves() {
    let store = Store::new(4);
    in_script(&store.world, script_persistence_seam(), |ctx| {
        ctx.options().save(&mut golden_options()).expect("saves");
        let write = ctx.options().reset_field::<GoldenOptions>("quality").expect("resets");
        assert_eq!(ctx.options().get::<GoldenOptions>(), Ok(expected_after_field_reset()));
        store.finish(write).expect("writes");
    });
    let mut expected = expected_after_field_reset();
    let stored = store.options_on_disk().load_raw(GoldenOptions::TYPE_ID).expect("reads");
    assert_eq!(stored, Some(acacia_tree::write(&mut expected).expect("writes")));
}

/// The golden options with `quality` set back to its default.
fn expected_after_field_reset() -> GoldenOptions {
    GoldenOptions {
        master_volume: 0.5,
        quality: String::from("high"),
    }
}

#[test]
fn reset_field_takes_the_stored_key_of_a_field_the_type_stores() {
    let store = Store::new(4);
    in_script(&store.world, script_persistence_seam(), |ctx| {
        for field in ["masterVolume", "volume", "  "] {
            let error = ctx.options().reset_field::<GoldenOptions>(field).err();
            assert!(
                matches!(error, Some(PersistenceError::InvalidArgument(_))),
                "{field}: {error:?}"
            );
        }
    });
    let stored = store.options_on_disk().load_raw(GoldenOptions::TYPE_ID).expect("reads");
    assert_eq!(stored, None);
}

#[test]
fn a_stored_options_key_the_type_does_not_have_fails_strict() {
    let store = Store::new(4);
    let foreign = acacia_tree::write(&mut golden_save()).expect("writes");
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
            assert_eq!(ctx.save_system().exists("slot_0"), Err(why.clone()));
            assert_eq!(ctx.save_system().list_slots(), Err(why.clone()));
            assert!(!ctx.save_system().get_storage_status().is_available());
            assert_eq!(ctx.options().get::<GoldenOptions>(), Err(why.clone()));
        });
    }
}

#[test]
fn script_async_saves_status_register_and_auto_save_round_trip() {
    let store = Store::new(4);
    let heard = std::sync::Arc::new(std::sync::Mutex::new(Vec::<&str>::new()));
    in_script(&store.world, script_persistence_seam(), |ctx| {
        let saves = ctx.save_system();
        assert!(saves.get_storage_status().is_available());

        saves.register::<GoldenSave>().expect("registers save");
        let save_schemas = ctx.persistence_registry().get_save_schemas().expect("save schemas");
        assert!(save_schemas.iter().any(|s| s.name == GoldenSave::NAME));

        let write = saves
            .write_async("slot_1", &mut golden_save(), None)
            .expect("starts write");
        store.finish(write).expect("writes");
        let exists = saves.exists_async("slot_1").expect("starts exists");
        assert!(store.finish(exists).expect("exists"));
        let read = store
            .finish(saves.read_async::<GoldenSave>("slot_1").expect("starts read"))
            .expect("reads");
        assert!(read.exists);
        assert_eq!(read.data.expect("payload").level, "forest");

        let fallback = store
            .finish(
                saves
                    .read_or_default_async::<GoldenSave>("slot_2")
                    .expect("starts read_or_default"),
            )
            .expect("read_or_default");
        assert!(fallback.level.is_empty());

        let slots = store
            .finish(saves.list_slots_async().expect("starts list"))
            .expect("lists");
        assert_eq!(slots.len(), 1);
        assert_eq!(slots[0].name, "slot_1");

        store
            .finish(saves.delete_slot_async("slot_1").expect("starts delete"))
            .expect("deletes");
        let exists = saves.exists_async("slot_1").expect("starts exists");
        assert!(!store.finish(exists).expect("exists"));

        let mut config = acacia_script_host::ctx::AutoSaveConfig::new("autosave", golden_save);
        config.interval_seconds = 1.0;
        let (started, completed) = (heard.clone(), heard.clone());
        config.on_started = Some(Box::new(move || started.lock().unwrap().push("started")));
        config.on_completed = Some(Box::new(move || completed.lock().unwrap().push("completed")));
        saves.configure_auto_save(Some(config)).expect("configures auto save");
    });

    assert!(store.save_system().tick_auto_save(1.0).expect("ticks auto save"));
    assert_eq!(*heard.lock().unwrap(), ["started"]);
    store
        .save_system()
        .flush(std::time::Duration::from_secs(10))
        .expect("the auto-save write finishes");
    assert!(store.save_system().exists("autosave").expect("exists"));
    assert!(!store.save_system().tick_auto_save(0.0).expect("ticks auto save"));
    assert_eq!(*heard.lock().unwrap(), ["started", "completed"]);
}

#[test]
fn script_options_on_changed_and_options_attribute_schema_registration() {
    let store = Store::new(4);
    let schemas = acacia_script_host::collect_linked_options_schemas();
    let golden_schema = schemas
        .iter()
        .find(|schema| schema.name == GoldenOptions::NAME)
        .expect("#[options] registers GoldenOptions schema");
    assert_eq!(golden_schema.display_name, "GoldenOptions");
    assert_eq!(golden_schema.options_type_id, Some(GoldenOptions::TYPE_ID));
    assert_eq!(golden_schema.fields.len(), 2);

    let observed = std::sync::Arc::new(std::sync::Mutex::new(Vec::<f32>::new()));
    let observed_clone = observed.clone();
    in_script(&store.world, script_persistence_seam(), |ctx| {
        ctx.persistence_registry()
            .register_options::<GoldenOptions>(GoldenOptions::TYPE_ID, golden_schema.clone())
            .expect("registers options");
        let registered = ctx
            .persistence_registry()
            .get_options_schemas()
            .expect("options schemas");
        assert_eq!(registered.len(), 1);

        let handle = ctx
            .options()
            .on_changed::<GoldenOptions>(move |opts| {
                observed_clone.lock().unwrap().push(opts.master_volume);
            })
            .expect("subscribes");

        ctx.options().save(&mut golden_options()).expect("saves");
        ctx.options().reset::<GoldenOptions>().expect("resets");
        assert_eq!(ctx.options().remove_on_changed::<GoldenOptions>(handle), Ok(true));
        assert_eq!(ctx.options().remove_on_changed::<GoldenOptions>(handle), Ok(false));

        ctx.options().save(&mut golden_options()).expect("saves after remove");
    });
    assert_eq!(*observed.lock().unwrap(), vec![0.5, 1.0]);
}

#[test]
fn a_save_system_taken_in_a_script_saves_on_another_thread() {
    let store = Store::new(4);
    let saves = in_script(&store.world, script_persistence_seam(), |ctx| ctx.save_system());

    let write = std::thread::spawn(move || {
        saves
            .write("slot_0", &mut golden_save(), Some(&chapter_metadata()))
            .expect("writes");
        saves
            .write_async("slot_1", &mut golden_save(), None)
            .expect("starts the write")
    })
    .join()
    .expect("the thread finishes");
    store.finish(write).expect("writes");

    let document = store.save_system().read_raw("slot_0").expect("reads").expect("a save");
    assert_eq!(document.data, fixture("persistence/save.aval"));
    assert_eq!(document.metadata, chapter_metadata().custom);
    in_script(&store.world, script_persistence_seam(), |ctx| {
        let read = ctx.save_system().read::<GoldenSave>("slot_1").expect("reads");
        assert_eq!(read.data.expect("a save").level, "forest");
    });
}

#[test]
fn options_taken_in_a_script_save_on_another_thread() {
    let store = Store::new(4);
    let options = in_script(&store.world, script_persistence_seam(), |ctx| ctx.options());

    let write = std::thread::spawn(move || options.save(&mut golden_options()).expect("starts the write"))
        .join()
        .expect("the thread finishes");

    in_script(&store.world, script_persistence_seam(), |ctx| {
        assert_eq!(ctx.options().get::<GoldenOptions>(), Ok(golden_options()));
    });
    store.finish(write).expect("writes");
    let stored = store.options_on_disk().load_raw(GoldenOptions::TYPE_ID).expect("reads");
    assert_eq!(stored, Some(fixture("persistence/options.aval")));
}

#[test]
fn a_script_read_started_after_a_write_on_another_thread_sees_it() {
    let store = Store::new(4);
    let saves = in_script(&store.world, script_persistence_seam(), |ctx| ctx.save_system());
    let (started, write_started) = std::sync::mpsc::channel();

    let writer = std::thread::spawn(move || {
        let write = saves
            .write_async("slot_2", &mut golden_save(), None)
            .expect("starts the write");
        started.send(()).expect("the script waits");
        write
    });
    write_started.recv().expect("the write starts");
    let read = in_script(&store.world, script_persistence_seam(), |ctx| {
        ctx.save_system()
            .read_async::<GoldenSave>("slot_2")
            .expect("starts the read")
    });

    let read = store.finish(read).expect("reads");
    assert_eq!(read.data.expect("the write landed first").level, "forest");
    store
        .finish(writer.join().expect("the thread finishes"))
        .expect("writes");
}
