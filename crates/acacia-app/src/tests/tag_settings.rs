use crate::{SettingsProvider, TagSettings};
use acacia_binary::{Table, Value};
use acacia_ecs::{TagRegistry, World};

#[test]
fn tag_settings_reject_unknown_live_memberships_atomically() {
    let mut world = World::new();
    TagSettings {
        tags: vec!["Actor.Enemy".into()],
    }
    .prepare_apply(&world)
    .unwrap()(&mut world);
    let entity = world.spawn();
    world.set_tags(entity, ["Actor.Enemy"]).unwrap();
    assert!(TagSettings::default().prepare_apply(&world).is_err());
    assert!(
        world
            .resource::<TagRegistry>()
            .resolve("Actor.Enemy")
            .is_ok()
    );
    let mut table = Table::new();
    table.insert(
        "tags".into(),
        Value::Array(vec![Value::String("Actor..Enemy".into())]),
    );
    assert!(TagSettings::from_value_table(&table).is_err());
}
