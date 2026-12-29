use super::*;

const LAYOUT_FINGERPRINT: u64 = 0x9a6d_4467_667b_832d;

fn make_id(n: u64) -> ScriptTypeId {
    ScriptTypeId::from_raw_unchecked(n)
}

fn register(map: &mut ScriptTypeMap, id: u64, name: &str) {
    map.register(make_id(id), name.to_owned(), LAYOUT_FINGERPRINT, CallbackMask::ALL);
}

#[test]
fn register_and_lookup() {
    let mut map = ScriptTypeMap::new();
    register(&mut map, 1, "Player");

    assert!(map.is_registered(make_id(1)));
    assert!(!map.is_registered(make_id(2)));
    assert_eq!(map.type_name(make_id(1)), Some("Player"));
    assert_eq!(map.callback_mask(make_id(1)), Some(CallbackMask::ALL));
    assert_eq!(map.layout_fingerprint(make_id(1)), Some(LAYOUT_FINGERPRINT));
    assert_eq!(map.iter_script_types().copied().collect::<Vec<_>>(), vec![make_id(1)]);
}

#[test]
fn register_overwrites_dispatch_metadata_and_preserves_storage_metadata() {
    let mut map = ScriptTypeMap::new();
    register(&mut map, 1, "Old");
    map.set_execution_order(make_id(1), 17);
    map.set_required_components(make_id(1), vec![make_id(2)]);
    map.register_field_blob(make_id(1), 24, 16, 20);
    map.register(make_id(1), "New".to_owned(), LAYOUT_FINGERPRINT, CallbackMask::NONE);

    assert_eq!(map.type_name(make_id(1)), Some("New"));
    assert_eq!(map.callback_mask(make_id(1)), Some(CallbackMask::NONE));
    assert_eq!(map.execution_order(make_id(1)), 17);
    assert_eq!(map.required_components(make_id(1)), &[make_id(2)]);
    assert_eq!(map.field_blob_size(make_id(1)), 24);
    assert_eq!(map.field_blob_alignment(make_id(1)), 16);
    assert_eq!(map.user_field_size(make_id(1)), 20);
    assert_eq!(map.iter_script_types().count(), 1);
}

#[test]
fn unregistered_returns_defaults() {
    let map = ScriptTypeMap::new();
    assert_eq!(map.type_name(make_id(99)), None);
    assert_eq!(map.callback_mask(make_id(99)), None);
    assert_eq!(map.get(make_id(99)), None);
    assert_eq!(map.execution_order(make_id(99)), 0);
    assert_eq!(map.field_blob_size(make_id(99)), 0);
    assert_eq!(map.field_blob_alignment(make_id(99)), 1);
    assert_eq!(map.user_field_size(make_id(99)), 0);
    assert!(map.required_components(make_id(99)).is_empty());
}

#[test]
fn runtime_metadata_mutators_store_values() {
    let mut map = ScriptTypeMap::new();
    register(&mut map, 1, "Test");
    map.set_execution_order(make_id(1), -50);
    map.set_required_components(make_id(1), vec![make_id(10), make_id(20)]);

    assert_eq!(map.execution_order(make_id(1)), -50);
    assert_eq!(map.required_components(make_id(1)), &[make_id(10), make_id(20)]);
}

#[test]
fn mutators_ignore_unregistered_types() {
    let mut map = ScriptTypeMap::new();
    map.set_execution_order(make_id(99), 42);
    map.set_required_components(make_id(99), vec![make_id(10)]);
    map.register_field_blob(make_id(99), 20, 16, 12);

    assert_eq!(map.execution_order(make_id(99)), 0);
    assert!(map.required_components(make_id(99)).is_empty());
    assert_eq!(map.field_blob_size(make_id(99)), 0);
}

#[test]
fn dispatch_registration_index_tracks_many_types_and_staged_commit_order() {
    const TYPE_COUNT: usize = 4_096;

    let mut map = ScriptTypeMap::new();
    for index in 0..TYPE_COUNT {
        register(&mut map, index as u64 + 1, &format!("Script{index}"));
    }
    for index in 0..TYPE_COUNT {
        assert_eq!(
            map.dispatch_registration_index(make_id(index as u64 + 1)),
            Some(index as u32)
        );
    }

    map.begin_registration_set();
    for index in (0..TYPE_COUNT).rev() {
        register(&mut map, index as u64 + 1, &format!("ReloadedScript{index}"));
    }
    assert_eq!(map.dispatch_registration_index(make_id(1)), Some(0));

    map.commit_registration_set();
    for index in 0..TYPE_COUNT {
        assert_eq!(
            map.dispatch_registration_index(make_id(index as u64 + 1)),
            Some((TYPE_COUNT - index - 1) as u32)
        );
    }
}

#[test]
fn field_blob_metadata_registers_and_clears() {
    let mut map = ScriptTypeMap::new();
    register(&mut map, 1, "Test");
    assert_eq!(map.field_blob_size(make_id(1)), 0);
    assert_eq!(map.field_blob_alignment(make_id(1)), 1);

    map.register_field_blob(make_id(1), 20, 16, 12);
    assert_eq!(map.field_blob_size(make_id(1)), 20);
    assert_eq!(map.field_blob_alignment(make_id(1)), 16);
    assert_eq!(map.user_field_size(make_id(1)), 12);

    map.clear_field_blob(make_id(1));
    assert_eq!(map.field_blob_size(make_id(1)), 0);
    assert_eq!(map.field_blob_alignment(make_id(1)), 1);
    assert_eq!(map.user_field_size(make_id(1)), 0);
}

#[test]
fn staged_registration_is_atomic_and_abortable() {
    let mut map = ScriptTypeMap::new();
    register(&mut map, 1, "Active");
    let initial_revision = map.dispatch_revision();

    map.begin_registration_set();
    register(&mut map, 2, "Staged");
    assert!(map.registration_set_active());
    assert!(map.is_registered(make_id(1)));
    assert!(!map.is_registered(make_id(2)));
    assert!(map.is_registration_registered(make_id(2)));
    map.abort_registration_set();
    assert!(!map.registration_set_active());
    assert_eq!(map.dispatch_revision(), initial_revision);

    map.begin_registration_set();
    register(&mut map, 2, "Committed");
    map.set_execution_order(make_id(2), 7);
    map.set_required_components(make_id(2), vec![make_id(3)]);
    map.set_required_native_components(make_id(2), vec!["acacia.audio.AudioListener3D".into()]);
    map.register_field_blob(make_id(2), 32, 8, 28);
    assert_eq!(map.registration_info(make_id(2)).unwrap().execution_order, 7);
    map.commit_registration_set();

    assert!(!map.is_registered(make_id(1)));
    assert!(map.is_registered(make_id(2)));
    assert_eq!(map.execution_order(make_id(2)), 7);
    assert_eq!(map.required_components(make_id(2)), &[make_id(3)]);
    assert_eq!(
        map.required_native_components(make_id(2)),
        ["acacia.audio.AudioListener3D"]
    );
    assert_eq!(map.field_blob_size(make_id(2)), 32);
    assert_ne!(map.dispatch_revision(), initial_revision);
}

#[test]
fn direct_metadata_revisions_advance_only_for_relevant_changes() {
    let mut map = ScriptTypeMap::new();
    let initial_active = map.active_revision();
    let script_type_id = make_id(1);

    register(&mut map, 1, "Player");
    assert_eq!(map.active_revision(), initial_active + 1);
    let dispatch_revision = map.dispatch_revision();
    let active_revision = map.active_revision();

    register(&mut map, 1, "RenamedPlayer");
    assert_eq!(map.dispatch_revision(), dispatch_revision);
    assert_eq!(map.active_revision(), active_revision);

    map.register(
        script_type_id,
        "RenamedPlayer".to_owned(),
        LAYOUT_FINGERPRINT + 1,
        CallbackMask::ALL,
    );
    assert_eq!(map.dispatch_revision(), dispatch_revision);
    assert_eq!(map.active_revision(), active_revision + 1);

    map.register(
        script_type_id,
        "RenamedPlayer".to_owned(),
        LAYOUT_FINGERPRINT + 1,
        CallbackMask::NONE,
    );
    assert_ne!(map.dispatch_revision(), dispatch_revision);
    assert_eq!(map.active_revision(), active_revision + 1);

    let callback_revision = map.dispatch_revision();
    map.set_required_components(script_type_id, vec![make_id(2)]);
    assert_eq!(map.dispatch_revision(), callback_revision);
    assert_eq!(map.active_revision(), active_revision + 2);

    map.set_execution_order(script_type_id, 10);
    assert_ne!(map.dispatch_revision(), callback_revision);
    assert_eq!(map.active_revision(), active_revision + 3);
}

#[test]
fn field_metadata_revision_ignores_identical_writes() {
    let mut map = ScriptTypeMap::new();
    register(&mut map, 1, "Player");

    let revision = map.active_revision();
    map.register_field_blob(make_id(1), 24, 8, 20);
    assert_eq!(map.active_revision(), revision + 1);
    map.register_field_blob(make_id(1), 24, 8, 20);
    assert_eq!(map.active_revision(), revision + 1);
    map.clear_field_blob(make_id(1));
    assert_eq!(map.active_revision(), revision + 2);
    map.clear_field_blob(make_id(1));
    assert_eq!(map.active_revision(), revision + 2);
}

#[test]
fn staged_registration_revisions_are_atomic_and_projected() {
    let mut map = ScriptTypeMap::new();
    register(&mut map, 1, "First");
    register(&mut map, 2, "Second");
    let initial_dispatch = map.dispatch_revision();
    let initial_active = map.active_revision();

    map.begin_registration_set();
    register(&mut map, 2, "Second");
    register(&mut map, 1, "First");
    assert_eq!(map.dispatch_revision(), initial_dispatch);
    assert_eq!(map.active_revision(), initial_active);
    map.abort_registration_set();
    assert_eq!(map.dispatch_revision(), initial_dispatch);
    assert_eq!(map.active_revision(), initial_active);

    map.begin_registration_set();
    register(&mut map, 2, "Second");
    register(&mut map, 1, "First");
    map.commit_registration_set();
    assert_ne!(map.dispatch_revision(), initial_dispatch);
    assert_eq!(map.active_revision(), initial_active);

    let dispatch_revision = map.dispatch_revision();
    map.begin_registration_set();
    register(&mut map, 2, "Second");
    register(&mut map, 1, "First");
    map.set_required_components(make_id(1), vec![make_id(2)]);
    map.commit_registration_set();
    assert_eq!(map.dispatch_revision(), dispatch_revision);
    assert_eq!(map.active_revision(), initial_active + 1);
}

#[test]
fn staged_register_inherits_blob_layout_only_when_fingerprint_matches() {
    let mut map = ScriptTypeMap::new();
    let id = make_id(1);
    register(&mut map, 1, "Hero");
    map.register_field_blob(id, 16, 8, 12);

    map.begin_registration_set();
    map.register(id, "Hero".to_owned(), LAYOUT_FINGERPRINT, CallbackMask::ALL);
    let same = map.registration_info(id).unwrap();
    assert_eq!(
        (same.field_blob_size, same.field_blob_alignment, same.user_field_size),
        (16, 8, 12)
    );
    map.abort_registration_set();

    map.begin_registration_set();
    map.register(id, "Hero".to_owned(), LAYOUT_FINGERPRINT + 1, CallbackMask::ALL);
    let changed = map.registration_info(id).unwrap();
    assert_eq!(
        (
            changed.field_blob_size,
            changed.field_blob_alignment,
            changed.user_field_size
        ),
        (0, 1, 0)
    );
    map.abort_registration_set();
}

#[test]
fn len_and_is_empty() {
    let mut map = ScriptTypeMap::new();
    assert!(map.is_empty());

    register(&mut map, 1, "A");
    assert!(!map.is_empty());
    assert_eq!(map.len(), 1);
}
