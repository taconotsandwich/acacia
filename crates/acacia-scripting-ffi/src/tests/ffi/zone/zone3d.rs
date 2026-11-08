use super::*;
use acacia_binary::binary_value;
use acacia_core::{AssetId, AssetRef, Entity};
use acacia_ecs::world::World;
use acacia_loader::{AssetServer, HandleState};
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_world};
use acacia_scripting_core::ffi::entity::acacia_entity_create;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_zone::ZoneProfile;
use glam::Vec3;
use std::mem::MaybeUninit;

fn zone_world() -> World {
    let mut world = World::new();
    world.register_component::<Zone3D>("Zone3D");
    world
}

/// A world with an asset server and the zone core installed, so zone
/// profiles load.
fn server_world() -> World {
    let mut world = World::new();
    world.insert_resource(AssetServer::new());
    acacia_zone::install(&mut world);
    world
}

/// An entity carrying a default `Zone3D`: the setter updates an existing
/// zone and never inserts one.
fn create_zone() -> FfiEntity {
    let entity = acacia_entity_create();
    write_world(|world| world.add_component(Entity::from(entity), Zone3D::default()))
        .expect("world pointer set");
    entity
}

/// The fields of a default `Zone3D`, as they cross the boundary.
fn defaults() -> FfiZone3D {
    FfiZone3D {
        profile: AssetRef::<ZoneProfile>::new(AssetId::NIL).to_bytes(),
        box_size: Vec3::ONE,
        sphere_radius: 0.5,
        priority: 0,
        blend_distance: 0.0,
        weight: 1.0,
        layers: 1,
        shape: FfiZoneShape3D::GLOBAL,
    }
}

fn get(entity: FfiEntity) -> Result<FfiZone3D, StatusCode> {
    let mut out = MaybeUninit::uninit();
    match acacia_zone3d_get(entity, Some(&mut out)) {
        // SAFETY: the export returned Ok, so it wrote the slot.
        StatusCode::Ok => Ok(unsafe { out.assume_init() }),
        status => Err(status),
    }
}

fn set(entity: FfiEntity, data: FfiZone3D) -> StatusCode {
    acacia_zone3d_set(entity, Some(&data))
}

fn profile_of(entity: FfiEntity) -> (AssetId, HandleState) {
    read_world(|world| {
        let zone = world.get_component::<Zone3D>(Entity::from(entity)).unwrap();
        (zone.profile.id(), zone.profile.state())
    })
    .unwrap()
}

fn with_profile(id: AssetId) -> FfiZone3D {
    FfiZone3D {
        profile: AssetRef::<ZoneProfile>::new(id).to_bytes(),
        ..defaults()
    }
}

#[test]
fn a_zone_reads_its_authored_fields() {
    let mut world = zone_world();
    enter_world(&mut world, |_| {
        let entity = create_zone();

        assert_eq!(get(entity), Ok(defaults()));
    })
    .expect("no world is bound");
}

#[test]
fn authored_fields_written_through_the_boundary_reach_the_zone() {
    let mut world = zone_world();
    enter_world(&mut world, |_| {
        let entity = create_zone();
        let profile = AssetId::new();
        let data = FfiZone3D {
            profile: AssetRef::<ZoneProfile>::new(profile).to_bytes(),
            box_size: Vec3::new(2.0, 3.0, 4.0),
            sphere_radius: 5.0,
            priority: -2,
            blend_distance: 1.5,
            weight: 0.25,
            layers: 0b110,
            shape: FfiZoneShape3D::SPHERE,
        };

        assert_eq!(set(entity, data), StatusCode::Ok);
        assert_eq!(get(entity), Ok(data));
        read_world(|world| {
            let zone = world.get_component::<Zone3D>(Entity::from(entity)).unwrap();
            assert_eq!(zone.shape, ZoneShape3D::Sphere);
            assert_eq!(zone.box_size, Vec3::new(2.0, 3.0, 4.0));
            assert_eq!(zone.sphere_radius, 5.0);
            assert_eq!(zone.priority, -2);
            assert_eq!(zone.blend_distance, 1.5);
            assert_eq!(zone.weight, 0.25);
            assert_eq!(zone.layers, 0b110);
            assert_eq!(zone.profile.id(), profile);
        })
        .unwrap();

        let data = FfiZone3D {
            shape: FfiZoneShape3D::BOX,
            ..data
        };
        assert_eq!(set(entity, data), StatusCode::Ok);
        assert_eq!(get(entity), Ok(data));
    })
    .expect("no world is bound");
}

#[test]
fn invalid_fields_are_refused_and_leave_the_zone_unchanged() {
    let mut world = zone_world();
    enter_world(&mut world, |_| {
        let entity = create_zone();
        let valid = defaults();
        let cases: [(FfiZone3D, &str); 10] = [
            (
                FfiZone3D {
                    shape: FfiZoneShape3D(3),
                    ..valid
                },
                "shape must be 0 (Global), 1 (Box) or 2 (Sphere)",
            ),
            (
                FfiZone3D {
                    box_size: Vec3::new(1.0, -1.0, 1.0),
                    ..valid
                },
                "box_size must be finite and not negative",
            ),
            (
                FfiZone3D {
                    box_size: Vec3::new(1.0, 1.0, f32::NAN),
                    ..valid
                },
                "box_size must be finite and not negative",
            ),
            (
                FfiZone3D {
                    sphere_radius: -0.5,
                    ..valid
                },
                "sphere_radius must be finite and not negative",
            ),
            (
                FfiZone3D {
                    sphere_radius: f32::INFINITY,
                    ..valid
                },
                "sphere_radius must be finite and not negative",
            ),
            (
                FfiZone3D {
                    blend_distance: -1.0,
                    ..valid
                },
                "blend_distance must be finite and not negative",
            ),
            (
                FfiZone3D {
                    blend_distance: f32::NAN,
                    ..valid
                },
                "blend_distance must be finite and not negative",
            ),
            (
                FfiZone3D {
                    weight: 1.5,
                    ..valid
                },
                "weight must be in [0, 1]",
            ),
            (
                FfiZone3D {
                    weight: -0.1,
                    ..valid
                },
                "weight must be in [0, 1]",
            ),
            (
                FfiZone3D {
                    weight: f32::NAN,
                    ..valid
                },
                "weight must be in [0, 1]",
            ),
        ];

        for (data, message) in cases {
            assert_eq!(set(entity, data), StatusCode::InvalidArgument, "{message}");
            assert_eq!(peek_last_error(), message);
            assert_eq!(get(entity), Ok(valid), "a refused write changed the zone");
        }
    })
    .expect("no world is bound");
}

#[test]
fn an_entity_without_a_zone_is_reported() {
    let mut world = zone_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();

        assert_eq!(get(entity), Err(StatusCode::ComponentNotFound));
        assert_eq!(peek_last_error(), "entity has no Zone3D");
        assert_eq!(set(entity, defaults()), StatusCode::ComponentNotFound);
        assert_eq!(peek_last_error(), "entity has no Zone3D");
        assert!(
            read_world(|world| world
                .get_component::<Zone3D>(Entity::from(entity))
                .is_none())
            .unwrap()
        );
    })
    .expect("no world is bound");
}

#[test]
fn null_pointers_are_refused() {
    let mut world = zone_world();
    enter_world(&mut world, |_| {
        let entity = create_zone();

        let status = acacia_zone3d_get(entity, None);
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out: null pointer");
        let status = acacia_zone3d_set(entity, None);
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "data: null pointer");
    })
    .expect("no world is bound");
}

#[test]
fn a_new_profile_starts_loading_through_the_asset_server() {
    let mut world = server_world();
    let id = AssetId::new();
    let empty = binary_value::encode(&ZoneProfile::new().to_value().unwrap());
    let loaded = world
        .resource::<AssetServer>()
        .load_from_bytes::<ZoneProfile>(id, &empty);
    assert_eq!(loaded.state(), HandleState::Loaded);
    enter_world(&mut world, |_| {
        let entity = create_zone();

        assert_eq!(set(entity, with_profile(id)), StatusCode::Ok);
        assert_eq!(profile_of(entity), (id, HandleState::Loaded));

        // Clearing the profile leaves the zone without one.
        assert_eq!(set(entity, with_profile(AssetId::NIL)), StatusCode::Ok);
        assert_eq!(profile_of(entity), (AssetId::NIL, HandleState::NotLoaded));
    })
    .expect("no world is bound");
}

#[test]
fn without_an_asset_server_the_zone_keeps_the_profile_id() {
    let mut world = zone_world();
    enter_world(&mut world, |_| {
        let entity = create_zone();
        let id = AssetId::new();

        assert_eq!(set(entity, with_profile(id)), StatusCode::Ok);
        assert_eq!(profile_of(entity), (id, HandleState::NotLoaded));
    })
    .expect("no world is bound");
}
