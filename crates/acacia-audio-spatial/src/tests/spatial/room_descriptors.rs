use super::*;
use acacia_ecs::{Component, World};

fn round_trip<T: Component + Clone>(name: &'static str, register: fn(&mut NodeComponentRegistry), value: &T) -> T {
    let mut world = World::new();
    world.register_component::<T>(name);
    let mut registry = NodeComponentRegistry::new();
    register(&mut registry);
    let entity = world.spawn();
    world.add_component(entity, value.clone());

    let descriptor = registry.get_by_name(name).unwrap();
    let encoded = (descriptor.serialize_fn.as_ref().unwrap())(&world, entity)
        .unwrap()
        .expect("the component is present");
    let loaded = world.spawn();
    (descriptor.deserialize_fn)(&mut world, loaded, &encoded).unwrap();
    world.get_component::<T>(loaded).unwrap().clone()
}

fn decode<T: Component + Clone>(
    name: &'static str,
    register: fn(&mut NodeComponentRegistry),
    table: Table,
) -> Result<T, NodeError> {
    let mut world = World::new();
    world.register_component::<T>(name);
    let mut registry = NodeComponentRegistry::new();
    register(&mut registry);
    let entity = world.spawn();
    let descriptor = registry.get_by_name(name).unwrap();
    (descriptor.deserialize_fn)(&mut world, entity, &Value::Table(table))?;
    Ok(world.get_component::<T>(entity).unwrap().clone())
}

#[test]
fn a_room_round_trips_with_its_references() {
    let room = AudioRoom::default()
        .with_name("Hall")
        .unwrap()
        .with_room_tone(Some("audio/hall_tone".into()))
        .unwrap()
        .with_room_tone_volume(0.25)
        .unwrap()
        .with_wall_material(Some("materials/brick".into()))
        .unwrap();
    let loaded = round_trip("AudioRoom", register_audio_room_descriptor, &room);
    assert_eq!(loaded, room);
}

#[test]
fn a_portal_round_trips_with_one_side_absent() {
    let portal = AudioPortal::default()
        .with_name("Door")
        .unwrap()
        .with_front_room(Some("Hall".into()))
        .unwrap()
        .with_back_room(None)
        .unwrap()
        .with_openness(0.75)
        .unwrap();
    let loaded = round_trip("AudioPortal", register_audio_portal_descriptor, &portal);
    assert_eq!(loaded, portal);
}

#[test]
fn an_empty_table_decodes_the_authoring_defaults() {
    let room: AudioRoom = decode("AudioRoom", register_audio_room_descriptor, Table::new()).unwrap();
    assert_eq!(room.name(), "Room");
    assert_eq!(room.room_tone_volume(), 1.0);
    assert_eq!(room.room_tone(), None);
    assert_eq!(room.wall_material(), None);
    room.validate().unwrap();

    let mut portal: AudioPortal = decode("AudioPortal", register_audio_portal_descriptor, Table::new()).unwrap();
    assert_eq!(portal, AudioPortal::default());
    assert!(portal.validate().is_err());
    portal.set_front_room(Some("Hall".into())).unwrap();
    portal.validate().unwrap();
}

#[test]
fn an_empty_reference_reads_as_absent() {
    let mut table = Table::new();
    table.insert("RoomTone".to_string(), Value::String(String::new()));
    table.insert("WallMaterial".to_string(), Value::String(String::new()));
    let room: AudioRoom = decode("AudioRoom", register_audio_room_descriptor, table).unwrap();
    assert_eq!(room.room_tone(), None);
    assert_eq!(room.wall_material(), None);

    let mut portal_table = Table::new();
    portal_table.insert("FrontRoom".to_string(), Value::String(String::new()));
    let portal: AudioPortal = decode("AudioPortal", register_audio_portal_descriptor, portal_table).unwrap();
    assert_eq!(portal.front_room(), None);
}

#[test]
fn a_surface_round_trips_its_material() {
    let surface = AudioSurface {
        material: "materials/brick".into(),
    };
    let loaded = round_trip("AudioSurface", register_audio_surface_descriptor, &surface);
    assert_eq!(loaded, surface);
}
