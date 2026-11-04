use super::*;
use acacia_ecs::{Component, World};

fn round_trip<T: Component + Clone>(
    name: &'static str,
    register: fn(&mut NodeComponentRegistry),
    value: &T,
) -> T {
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

fn decode(table: Table) -> Result<AudioRoom, NodeError> {
    let mut world = World::new();
    world.register_component::<AudioRoom>("AudioRoom");
    let mut registry = NodeComponentRegistry::new();
    register_audio_room_descriptor(&mut registry);
    let entity = world.spawn();
    let descriptor = registry.get_by_name("AudioRoom").unwrap();
    (descriptor.deserialize_fn)(&mut world, entity, &Value::Table(table))?;
    let room = world.get_component::<AudioRoom>(entity).unwrap().clone();
    Ok(room)
}

#[test]
fn a_room_round_trips_with_a_sphere_and_its_references() {
    let room = AudioRoom {
        name: "Hall".into(),
        bounds: ReverbZoneBounds::Sphere {
            center: Vec3::new(1.0, 2.0, 3.0),
            radius: 4.5,
        },
        priority: -3,
        reverb_bus: Some("Reverb".into()),
        reverb_level: 0.5,
        room_tone: Some("audio/hall_tone".into()),
        room_tone_volume: 0.25,
        wall_material: Some("materials/brick".into()),
    };
    let loaded = round_trip("AudioRoom", register_audio_room_descriptor, &room);
    assert_eq!(loaded, room);
}

#[test]
fn a_portal_round_trips_with_a_box_and_one_side_absent() {
    let portal = AudioPortal {
        name: "Door".into(),
        bounds: ReverbZoneBounds::Box {
            center: Vec3::new(1.0, 0.0, -1.0),
            half_extents: Vec3::new(0.5, 1.0, 0.125),
            rotation: Quat::from_xyzw(0.0, 0.6, 0.0, 0.8),
        },
        front_room: Some("Hall".into()),
        back_room: None,
        openness: 0.75,
    };
    let loaded = round_trip("AudioPortal", register_audio_portal_descriptor, &portal);
    assert_eq!(loaded, portal);
}

#[test]
fn an_empty_table_decodes_the_authoring_defaults() {
    let room = decode(Table::new()).unwrap();
    assert_eq!(room.name, "Room");
    assert_eq!(
        room.bounds,
        ReverbZoneBounds::Sphere {
            center: Vec3::ZERO,
            radius: 10.0
        }
    );
    assert_eq!((room.reverb_level, room.room_tone_volume), (1.0, 1.0));
    assert_eq!(room.reverb_bus, None);
    assert_eq!(room.room_tone, None);
    assert_eq!(room.wall_material, None);
    room.validate().unwrap();
}

#[test]
fn an_empty_reference_reads_as_absent() {
    let mut table = Table::new();
    table.insert("ReverbBus".to_string(), Value::String(String::new()));
    assert_eq!(decode(table).unwrap().reverb_bus, None);
}

#[test]
fn a_box_decodes_defaults_for_the_keys_it_omits() {
    let mut table = Table::new();
    table.insert("BoundsShape".to_string(), Value::String("Box".to_string()));
    assert_eq!(
        decode(table).unwrap().bounds,
        ReverbZoneBounds::Box {
            center: Vec3::ZERO,
            half_extents: Vec3::splat(5.0),
            rotation: Quat::IDENTITY,
        }
    );
}

#[test]
fn a_bad_shape_or_vector_is_rejected() {
    let mut shape = Table::new();
    shape.insert(
        "BoundsShape".to_string(),
        Value::String("Torus".to_string()),
    );
    assert!(decode(shape).is_err());

    let mut center = Table::new();
    center.insert("BoundsCenter".to_string(), floats([1.0_f32, 2.0]));
    assert!(decode(center).is_err());
}

#[test]
fn a_surface_round_trips_its_material() {
    let surface = AudioSurface {
        material: "materials/brick".into(),
    };
    let loaded = round_trip("AudioSurface", register_audio_surface_descriptor, &surface);
    assert_eq!(loaded, surface);
}
