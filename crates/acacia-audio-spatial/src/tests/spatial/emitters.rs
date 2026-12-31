use glam::{Quat, Vec3};

use super::*;
use crate::spatial::rooms::RoomGraph3D;
use crate::{AudioListener, AudioListenerBlend, AudioPortal, AudioRoom, ListenerState};

const FAR_LEFT: Vec3 = Vec3::new(-4.0, 0.0, 0.0);
const FAR_RIGHT: Vec3 = Vec3::new(4.0, 0.0, 0.0);

fn emitter(positions: &[Vec3], mode: MultiPositionMode) -> VoiceEmitter {
    let emitter = MultiPositionEmitter {
        positions: positions.to_vec(),
        mode,
    };
    VoiceEmitter::placed(&emitter, Vec3::ZERO, Quat::IDENTITY).unwrap()
}

fn listeners(positions: &[Vec3]) -> ListenerSet {
    let mut set = ListenerSet::default();
    for (slot, position) in positions.iter().enumerate() {
        set.set(
            slot,
            Some(AudioListener {
                state: ListenerState {
                    position: *position,
                    ..Default::default()
                },
                ..Default::default()
            }),
        )
        .unwrap();
    }
    set
}

fn empty() -> RoomGraph3D {
    RoomGraph3D::new(&[], &[])
}

fn settings() -> AudioDiffractionSettings {
    AudioDiffractionSettings::default()
}

fn close(actual: Vec3, expected: Vec3) {
    assert!(actual.distance(expected) < 1e-5, "{actual} != {expected}");
}

#[test]
fn the_entity_moves_and_turns_the_positions_but_never_scales_them() {
    let authored = MultiPositionEmitter {
        positions: vec![Vec3::X, Vec3::Y],
        mode: MultiPositionMode::MultiSource,
    };
    let turn = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
    let placed = VoiceEmitter::placed(&authored, Vec3::new(10.0, 0.0, 0.0), turn).unwrap();
    close(placed.positions[0], Vec3::new(10.0, 1.0, 0.0));
    close(placed.positions[1], Vec3::new(9.0, 0.0, 0.0));
    assert_eq!(placed.mode, MultiPositionMode::MultiSource);
}

#[test]
fn an_emitter_that_cannot_be_placed_is_refused() {
    let authored = MultiPositionEmitter {
        positions: vec![Vec3::X],
        mode: MultiPositionMode::SingleSource,
    };
    let lost = Vec3::new(f32::NAN, 0.0, 0.0);
    assert!(VoiceEmitter::placed(&authored, lost, Quat::IDENTITY).is_err());
    let nowhere = MultiPositionEmitter {
        positions: Vec::new(),
        mode: MultiPositionMode::SingleSource,
    };
    assert!(VoiceEmitter::placed(&nowhere, Vec3::ZERO, Quat::IDENTITY).is_err());
}

#[test]
fn nearest_goes_by_straight_line_and_a_tie_to_the_first() {
    let emitter = emitter(&[FAR_LEFT, FAR_RIGHT], MultiPositionMode::SingleSource);
    assert_eq!(emitter.nearest_position(Vec3::new(-0.1, 9.0, 0.0)), FAR_LEFT);
    assert_eq!(emitter.nearest_position(Vec3::new(0.1, 9.0, 0.0)), FAR_RIGHT);
    assert_eq!(emitter.nearest_position(Vec3::new(0.0, 9.0, 0.0)), FAR_LEFT);
}

#[test]
fn each_listener_gets_its_own_nearest_and_an_unselected_one_gets_nothing() {
    let emitter = emitter(&[FAR_LEFT, FAR_RIGHT], MultiPositionMode::SingleSource);
    let set = listeners(&[Vec3::new(-1.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0)]);
    let selection = AudioListenerSelection {
        mask: 0b11,
        blend: AudioListenerBlend::Weighted,
    };
    let paths = empty().emitter_paths(Vec3::ZERO, &emitter, &set, selection, &settings());
    assert_eq!(paths.0[0].unwrap().offset, FAR_LEFT);
    assert_eq!(paths.0[1].unwrap().offset, FAR_RIGHT);
    assert_eq!(paths.0[0].unwrap().gain, 1.0);

    let selection = AudioListenerSelection {
        mask: 0b10,
        blend: AudioListenerBlend::Nearest,
    };
    let paths = empty().emitter_paths(Vec3::ZERO, &emitter, &set, selection, &settings());
    assert_eq!(paths.0[0], None);
    assert_eq!(paths.0[1].unwrap().offset, FAR_RIGHT);
}

#[test]
fn only_multi_source_adds_taps_and_each_listener_names_its_own() {
    let positions = [FAR_LEFT, FAR_RIGHT, Vec3::Z];
    let graph = empty();
    let mut taps = Vec::new();
    let single = emitter(&positions, MultiPositionMode::SingleSource);
    graph.emitter_taps(Vec3::ZERO, &single, 0, Vec3::X, &settings(), &mut taps);
    assert!(taps.is_empty());

    let multi = emitter(&positions, MultiPositionMode::MultiSource);
    graph.emitter_taps(Vec3::ZERO, &multi, 0, Vec3::X, &settings(), &mut taps);
    graph.emitter_taps(Vec3::ZERO, &multi, 1, -Vec3::X, &settings(), &mut taps);
    assert_eq!(taps.len(), 4);
    let names: std::collections::HashSet<_> = taps.iter().map(|tap| tap.id).collect();
    assert_eq!(names.len(), 4);
    assert!(taps.iter().all(|tap| tap.delay_frames == 0));
    assert_eq!(
        taps.iter()
            .filter(|tap| tap.listener == 0)
            .map(|tap| tap.path.offset)
            .collect::<Vec<_>>(),
        // The listener is nearest the Z position, so that one is direct.
        [FAR_LEFT, FAR_RIGHT]
    );
}

fn room(name: &str, center: Vec3) -> (AudioRoom, i32, acacia_zone::ZoneGeometry3D) {
    (
        AudioRoom {
            name: name.into(),
            room_tone: None,
            room_tone_volume: 1.0,
            wall_material: None,
        },
        0,
        acacia_zone::ZoneGeometry3D::prepare(
            &acacia_zone::ZoneShape3D::Sphere { radius: 4.0 },
            center,
            glam::Quat::IDENTITY,
            Vec3::ONE,
        )
        .unwrap(),
    )
}

#[test]
fn a_position_in_another_room_is_heard_along_that_rooms_route() {
    let hall = room("Hall", Vec3::ZERO);
    let kitchen = room("Kitchen", Vec3::new(10.0, 0.0, 0.0));
    let door_geom = acacia_zone::ZoneGeometry3D::prepare(
        &acacia_zone::ZoneShape3D::Sphere { radius: 0.0001 },
        Vec3::new(5.0, 0.0, 0.0),
        glam::Quat::IDENTITY,
        Vec3::ONE,
    )
    .unwrap();
    let door = AudioPortal {
        name: "Door".into(),
        front_room: Some("Hall".into()),
        back_room: Some("Kitchen".into()),
        openness: 0.5,
    };
    let graph = RoomGraph3D::new(
        &[(&hall.0, hall.1, &hall.2), (&kitchen.0, kitchen.1, &kitchen.2)],
        &[(&door, &door_geom)],
    );
    let in_hall = Vec3::new(-2.0, 0.0, 0.0);
    let in_kitchen = Vec3::new(12.0, 0.0, 0.0);
    let voice = Vec3::new(1.0, 1.0, 0.0);
    let listener = Vec3::new(-1.0, 0.0, 0.0);
    let route = graph.path(in_kitchen, listener, &settings()).unwrap();
    assert!(route.gain < 1.0);

    let multi = emitter(&[in_hall, in_kitchen], MultiPositionMode::MultiSource);
    let mut taps = Vec::new();
    graph.emitter_taps(voice, &multi, 0, listener, &settings(), &mut taps);
    assert_eq!(taps.len(), 1);
    assert_eq!(taps[0].path.gain, route.gain);
    close(taps[0].path.offset, route.offset + (in_kitchen - voice));

    // With no way through, that position is silent and needs no tap.
    let walled_off = RoomGraph3D::new(&[(&hall.0, hall.1, &hall.2), (&kitchen.0, kitchen.1, &kitchen.2)], &[]);
    assert_eq!(walled_off.path(in_kitchen, listener, &settings()).unwrap().gain, 0.0);
    let mut taps = Vec::new();
    walled_off.emitter_taps(voice, &multi, 0, listener, &settings(), &mut taps);
    assert!(taps.is_empty());
}

mod descriptors {
    use acacia_binary::{Table, Value};
    use acacia_ecs::World;
    use acacia_node::{NodeComponentRegistry, NodeError};

    use super::*;
    use crate::spatial::rooms::descriptors::register_multi_position_emitter_descriptor;

    const NAME: &str = "MultiPositionEmitter";

    fn registered() -> (World, NodeComponentRegistry) {
        let mut world = World::new();
        world.register_component::<MultiPositionEmitter>(NAME);
        let mut registry = NodeComponentRegistry::new();
        register_multi_position_emitter_descriptor(&mut registry);
        (world, registry)
    }

    fn decode(table: Table) -> Result<MultiPositionEmitter, NodeError> {
        let (mut world, registry) = registered();
        let entity = world.spawn();
        let descriptor = registry.get_by_name(NAME).unwrap();
        (descriptor.deserialize_fn)(&mut world, entity, &Value::Table(table))?;
        let emitter = world.get_component::<MultiPositionEmitter>(entity).unwrap();
        Ok(emitter.clone())
    }

    #[test]
    fn an_emitter_round_trips_its_positions_and_mode() {
        let (mut world, registry) = registered();
        let value = MultiPositionEmitter {
            positions: vec![Vec3::new(1.0, 2.0, 3.0), Vec3::new(-4.0, 0.5, 6.0)],
            mode: MultiPositionMode::MultiSource,
        };
        let entity = world.spawn();
        world.add_component(entity, value.clone());
        let descriptor = registry.get_by_name(NAME).unwrap();
        let encoded = (descriptor.serialize_fn.as_ref().unwrap())(&world, entity)
            .unwrap()
            .expect("the component is present");
        let Value::Table(table) = &encoded else {
            panic!("a table");
        };
        assert_eq!(table.get("Mode").unwrap().as_str(), Some("MultiSource"));
        assert_eq!(table.get("Positions").unwrap().as_array().unwrap().len(), 2);

        let loaded = world.spawn();
        (descriptor.deserialize_fn)(&mut world, loaded, &encoded).unwrap();
        assert_eq!(*world.get_component::<MultiPositionEmitter>(loaded).unwrap(), value);
    }

    #[test]
    fn a_new_emitter_sounds_from_its_entity_in_single_source_mode() {
        let emitter = decode(Table::new()).unwrap();
        assert_eq!(emitter.positions, [Vec3::ZERO]);
        assert_eq!(emitter.mode, MultiPositionMode::SingleSource);
        emitter.validate().unwrap();
    }

    #[test]
    fn a_bad_mode_or_position_is_refused() {
        let mut table = Table::new();
        table.insert("Mode".to_string(), Value::String("Everywhere".to_string()));
        assert!(decode(table).is_err());

        let mut table = Table::new();
        let short = Value::Array(vec![Value::Float(1.0)]);
        table.insert("Positions".to_string(), Value::Array(vec![short]));
        assert!(decode(table).is_err());

        let mut table = Table::new();
        table.insert("Positions".to_string(), Value::Float(1.0));
        assert!(decode(table).is_err());
    }

    #[test]
    fn the_descriptor_has_the_authored_key() {
        let (_, registry) = registered();
        let key = acacia_api_desc::DescriptorKey::new("acacia.audio.MultiPositionEmitter").unwrap();
        assert!(registry.get_by_descriptor_key(&key).is_some());
    }
}
