use super::*;
#[test]
fn tags_persist_names_and_resolve_against_the_destination_registry() {
    let mut descriptors = NodeComponentRegistry::new();
    register_tags_descriptor(&mut descriptors);
    let descriptor = descriptors.get_by_name("Tags").unwrap();
    let mut source = acacia_ecs::World::new();
    source.insert_resource(TagRegistry::new(["Enemy.Boss", "Quest.Target"]).unwrap());
    let original = source.spawn();
    source
        .set_tags(original, ["Enemy.Boss", "Quest.Target"])
        .unwrap();
    let value = descriptor.serialize_fn.as_ref().unwrap()(&source, original)
        .unwrap()
        .unwrap();
    let mut target = acacia_ecs::World::new();
    target.insert_resource(TagRegistry::new(["Added", "Enemy.Boss", "Quest.Target"]).unwrap());
    let loaded = target.spawn();
    (descriptor.deserialize_fn)(&mut target, loaded, &value).unwrap();
    assert_eq!(
        descriptor.serialize_fn.as_ref().unwrap()(&target, loaded).unwrap(),
        Some(value)
    );
    let before = target.get_component::<Tags>(loaded).unwrap().clone();
    let mut invalid = Table::new();
    invalid.insert(
        "names".to_string(),
        Value::Array(alloc::vec![Value::String("Unknown".to_string())]),
    );
    assert!((descriptor.deserialize_fn)(&mut target, loaded, &Value::Table(invalid)).is_err());
    assert_eq!(*target.get_component::<Tags>(loaded).unwrap(), before);
}
