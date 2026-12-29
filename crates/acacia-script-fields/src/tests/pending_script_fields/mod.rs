use super::*;
use alloc::string::ToString;
use alloc::vec;

#[test]
fn default_is_empty() {
    let p = PendingScriptFields::default();
    assert!(p.scripts.is_empty());
}

#[test]
fn authored_enabled_state_tracks_replace_and_remove() {
    let mut pending = PendingScriptFields::default();
    pending.insert_authored_fields_with_enabled("Disabled".to_string(), Vec::new(), false);
    assert_eq!(pending.is_enabled("Disabled"), Some(false));
    pending.insert_authored_fields("Disabled".to_string(), vec![1]);
    assert_eq!(pending.is_enabled("Disabled"), Some(true));
    assert_eq!(pending.remove("Disabled"), Some(vec![1]));
    assert_eq!(pending.is_enabled("Disabled"), None);
}

#[test]
#[cfg(feature = "managed-data")]
fn stores_and_retrieves_script_data() {
    let mut p = PendingScriptFields::default();
    let blob = vec![0x42, 0x00, 0x80, 0xBF];
    p.scripts.insert("EnemyAI".to_string(), blob.clone());
    assert_eq!(p.scripts.get("EnemyAI").unwrap(), &blob);
    assert_eq!(p.origin("EnemyAI"), Some(PendingScriptFieldOrigin::AuthoredFields));
    p.insert_materialized("Clone".to_string(), blob.clone());
    assert_eq!(p.origin("Clone"), Some(PendingScriptFieldOrigin::MaterializedBlob));
    p.insert_existing_native("Reload".to_string());
    assert!(p.scripts["Reload"].is_empty());
    assert_eq!(
        p.origin("Reload"),
        Some(PendingScriptFieldOrigin::ExistingNativeStorage)
    );
    assert_eq!(p.remove("Reload"), Some(Vec::new()));
    assert_eq!(p.origin("Reload"), None);
    assert_eq!(p.remove("Clone"), Some(blob));
    assert_eq!(p.origin("Clone"), None);
    assert!(!p.is_empty());
    assert_eq!(p.remove("EnemyAI"), Some(vec![0x42, 0x00, 0x80, 0xBF]));
    assert!(p.is_empty());
}

#[test]
#[cfg(feature = "managed-data")]
fn enabled_state_tracks_insert_replace_and_remove() {
    let mut pending = PendingScriptFields::default();
    pending.insert_authored_fields_with_enabled("Disabled".to_string(), Vec::new(), false);
    assert_eq!(pending.is_enabled("Disabled"), Some(false));

    pending.insert_materialized("Disabled".to_string(), vec![1]);
    assert_eq!(pending.is_enabled("Disabled"), Some(true));

    pending.insert_materialized_with_enabled("Disabled".to_string(), vec![2], false);
    assert_eq!(pending.is_enabled("Disabled"), Some(false));
    assert_eq!(pending.remove("Disabled"), Some(vec![2]));
    assert_eq!(pending.is_enabled("Disabled"), None);
}

#[test]
#[cfg(feature = "managed-data")]
fn only_the_record_of_a_running_script_holds_live_fields() {
    use crate::field_map::{DYNAMIC_TAG_F32, LiveFieldType, LiveScriptFieldTypes};

    type Replace = fn(&mut PendingScriptFields);
    let replacements: [Replace; 4] = [
        |pending| pending.insert_authored_fields("Enemy".to_string(), vec![2]),
        |pending| pending.insert_materialized("Enemy".to_string(), vec![2]),
        |pending| pending.insert_existing_native("Enemy".to_string()),
        |pending| {
            pending.remove("Enemy");
        },
    ];
    let live_types =
        LiveScriptFieldTypes::from_iter_fields([("Speed".to_string(), LiveFieldType::scalar(DYNAMIC_TAG_F32))]);
    for replace in replacements {
        let mut pending = PendingScriptFields::default();
        pending.insert_materialized("Enemy".to_string(), vec![0]);
        pending.insert_live_fields_with_enabled("Enemy".to_string(), vec![1], false, live_types.clone());
        assert_eq!(pending.scripts["Enemy"], [1]);
        assert_eq!(pending.origin("Enemy"), Some(PendingScriptFieldOrigin::AuthoredFields));
        assert_eq!(pending.is_enabled("Enemy"), Some(false));
        assert!(pending.holds_live_fields("Enemy"));
        assert_eq!(pending.live_field_types("Enemy"), Some(&live_types));
        assert!(!pending.holds_live_fields("Player"));
        assert_eq!(pending.live_field_types("Player"), None);

        replace(&mut pending);

        assert!(!pending.holds_live_fields("Enemy"));
        assert_eq!(pending.live_field_types("Enemy"), None);
    }
}

#[test]
fn bundled_pending_fields_can_be_located_and_consumed_by_column_name() {
    use acacia_ecs::command::Bundle;

    let mut world = World::new();
    let entity = world.spawn();
    let mut pending = PendingScriptFields::default();
    pending.insert_authored_fields_with_enabled("EnemyAI".to_string(), vec![1, 2, 3], false);
    (pending,).apply(entity, &mut world);

    let column = world
        .component_registry()
        .iter()
        .find(|info| info.name == PENDING_SCRIPT_FIELDS_COMPONENT_NAME)
        .expect("script hosts resolve the pending column by its registered name")
        .type_id;
    assert!(world.has_component_by_id(entity, column));
    let stored = world.get::<PendingScriptFields>(entity).unwrap();
    assert_eq!(stored.scripts["EnemyAI"], [1, 2, 3]);
    assert_eq!(stored.is_enabled("EnemyAI"), Some(false));
    drop(stored);
    assert!(world.remove_component_by_id(entity, column).unwrap());
    assert!(world.get::<PendingScriptFields>(entity).is_none());
}
