use acacia_binary::{Value, binary_value};
use acacia_core::AssetState;
use acacia_loader::{AssetLoader, AssetServer, LoadContext};
use acacia_node::{NodeComponent, NodeComponentRegistry};

use super::*;
use crate::Zone2D;

fn authored(source: &str) -> Value {
    toml::from_str(source).unwrap()
}
fn bytes(document: &Value) -> Vec<u8> {
    binary_value::encode(document).unwrap()
}
fn load(document: &Value, registry: &ZoneOverrideRegistry) -> Result<ZoneProfile, crate::ZoneError> {
    ZoneProfile::decode_bytes(&bytes(document), registry)
}
fn save(profile: &ZoneProfile) -> Value {
    binary_value::decode(&encode_zone_profile(profile).unwrap()).unwrap()
}
fn baked(density: f32) -> Vec<u8> {
    encode_zone_profile(&profile(fog(density))).unwrap()
}
fn partial_fog() -> Fog {
    Fog {
        density: SettingOverride::set(0.25),
        color: SettingOverride::inherit(Vector3::new(0.5, 0.25, 1.0)),
        enabled: SettingOverride::set(false),
    }
}

const PARTIAL_FOG: &str = r#"
type = "acacia.zone.zoneprofile"
[[overrides]]
type_name = "acacia.zone.tests.Fog"
fields = [
    { name = "density", overrides = true, value = 0.25 },
    { name = "color", overrides = false, value = [0.5, 0.25, 1.0] },
    { name = "enabled", overrides = true, value = false },
]
"#;

#[test]
fn a_profile_saves_each_field_under_its_override_type() {
    assert_eq!(save(&profile(partial_fog())), authored(PARTIAL_FOG));
}

#[test]
fn a_saved_profile_loads_back() {
    let registry = test_registry();
    let fog_type = binding::<Fog>(&registry);
    let wind_type = binding::<Wind>(&registry);
    let wind = Wind {
        speed: SettingOverride::set(3.5),
    };
    let mut profile = ZoneProfile::default();
    insert_zone_override(&mut profile, &fog_type, partial_fog()).unwrap();
    insert_zone_override(&mut profile, &wind_type, wind.clone()).unwrap();
    let loaded = load(&save(&profile), &registry).unwrap();
    assert_eq!(loaded.get(&fog_type).unwrap(), Some(partial_fog()));
    assert_eq!(loaded.get(&wind_type).unwrap(), Some(wind));
    assert_eq!(save(&loaded), save(&profile));
}

#[test]
fn an_authored_profile_loads_with_left_out_fields_at_their_default() {
    let registry = test_registry();
    let document = authored(
        r#"
type = "acacia.zone.zoneprofile"
[[overrides]]
type_name = "acacia.zone.tests.Fog"
fields = [{ name = "density", overrides = true, value = 2 }]
"#,
    );
    let loaded = load(&document, &registry).unwrap();
    let expected = Fog {
        density: SettingOverride::set(2.0),
        ..Fog::default()
    };
    assert_eq!(loaded.get(&binding::<Fog>(&registry)).unwrap(), Some(expected));
    assert_eq!(loaded.get(&binding::<Wind>(&registry)).unwrap(), None);
    let empty = load(&authored(r#"type = "acacia.zone.zoneprofile""#), &registry).unwrap();
    assert_eq!(empty.type_names().count(), 0);
}

#[test]
fn unknown_type_blocks_survive_authoring_and_resolve_on_registration() {
    let registry = ZoneOverrideRegistry::new_authoring();
    let document = authored(PARTIAL_FOG);
    let loaded = load(&document, &registry).unwrap();
    assert_eq!(loaded.type_names().collect::<Vec<_>>(), [Fog::schema().type_name]);
    assert_eq!(save(&loaded), document);
    let batch = registry.begin_registration("zone-tests").unwrap();
    let fog_type = batch.register::<Fog>().unwrap();
    batch.commit().unwrap();
    assert_eq!(loaded.get(&fog_type).unwrap(), Some(partial_fog()));
    registry.unregister("zone-tests").unwrap();
    assert_eq!(save(&loaded), document);
    assert_eq!(fog_type.schema().unwrap_err().code, crate::ZoneErrorCode::StaleBinding);
}

#[test]
fn unknown_type_blocks_fail_in_runtime_registry_and_block_unregistration_while_live() {
    let registry = ZoneOverrideRegistry::new_runtime();
    let document = authored(PARTIAL_FOG);
    let err = load(&document, &registry).unwrap_err();
    assert_eq!(err.code, crate::ZoneErrorCode::UnavailableContent);
    assert_eq!(err.type_name.as_deref(), Some(Fog::schema().type_name.as_str()));

    let batch = registry.begin_registration("zone-tests").unwrap();
    let fog_type = batch.register::<Fog>().unwrap();
    batch.commit().unwrap();

    let loaded = load(&document, &registry).unwrap();
    assert_eq!(loaded.get(&fog_type).unwrap(), Some(partial_fog()));

    let err = registry.unregister("zone-tests").unwrap_err();
    assert_eq!(err.code, crate::ZoneErrorCode::UnavailableContent);
    assert_eq!(loaded.get(&fog_type).unwrap(), Some(partial_fog()));
}

#[test]
fn malformed_profiles_fail_with_type_and_field_context() {
    let registry = test_registry();
    let malformed = [
        r#"type = "acacia.zone.other""#,
        r#"overrides = []"#,
        r#"type = "acacia.zone.zoneprofile"
shape = "Box""#,
        r#"type = "acacia.zone.zoneprofile"
overrides = 3"#,
        r#"type = "acacia.zone.zoneprofile"
overrides = { "acacia.zone.tests.Fog" = {} }"#,
    ];
    for source in malformed {
        assert!(load(&authored(source), &registry).is_err(), "{source}");
    }
    for fields in [
        r#"[{ name = "thickness", overrides = true, value = 1.0 }]"#,
        r#"[{ name = "density", overrides = true, value = "thick" }]"#,
        r#"[{ name = "density", value = 0.5 }]"#,
        r#"[{ name = "density", overrides = true, value = 0.5, curve = 2 }]"#,
        concat!(
            "[{ name = \"density\", overrides = true, value = 0.5 }, ",
            "{ name = \"density\", overrides = false, value = 0.3 }]",
        ),
    ] {
        let source = format!(
            "type = \"acacia.zone.zoneprofile\"\n[[overrides]]\n\
             type_name = \"acacia.zone.tests.Fog\"\nfields = {fields}\n"
        );
        let error = load(&authored(&source), &registry).unwrap_err();
        assert_eq!(error.type_name.as_deref(), Some("acacia.zone.tests.Fog"), "{error}");
    }
    assert!(load(&Value::Integer(3), &registry).is_err());
    let loader = crate::loader::ZoneProfileLoader::new(registry);
    assert!(
        loader
            .load(b"not a profile", &mut LoadContext::new(AssetId::new()))
            .is_err()
    );
}

#[test]
fn a_reloaded_profile_reaches_the_next_evaluation() {
    let mut world = node_world(true);
    let id = AssetId::new();
    let profile = world
        .resource::<AssetServer>()
        .load_from_bytes::<ZoneProfile>(id, &baked(0.25));
    spawn(
        &mut world,
        Zone3D {
            profile,
            ..Zone3D::default()
        },
        None,
    );
    assert_eq!(density_at(&mut world, Vec3::ZERO), 0.25);
    world
        .resource::<AssetServer>()
        .perform_reload(id, &baked(0.75))
        .unwrap();
    assert_eq!(density_at(&mut world, Vec3::ZERO), 0.75);
    assert!(
        world
            .resource::<AssetServer>()
            .perform_reload(id, b"not a profile")
            .is_err()
    );
    assert_eq!(density_at(&mut world, Vec3::ZERO), 0.75);
}

#[test]
fn publishing_a_profile_needs_the_world_asset_server() {
    let profile = profile(partial_fog());
    let error = profile
        .publish(&node_world(false), AssetId::NIL)
        .map(|_| ())
        .unwrap_err();
    assert_eq!(error.code, crate::ZoneErrorCode::UnavailableContent);
}

#[test]
fn a_published_profile_loads_and_republishing_under_its_id_replaces_it() {
    let world = node_world(true);
    let first = profile(partial_fog()).publish(&world, AssetId::NIL).unwrap();
    assert!(first.get().is_some());
    let again = ZoneProfile::default().publish(&world, first.id()).unwrap();
    assert_eq!(again.id(), first.id());
    assert!(again.get().is_some());
}

fn hydrate<Z: NodeComponent>(world: &mut World, zone: &Z) -> Entity {
    let deserialize = world
        .resource::<NodeComponentRegistry>()
        .get_by_name(Z::COMPONENT_NAME)
        .unwrap()
        .deserialize_fn
        .clone();
    let entity = world.spawn();
    deserialize(world, entity, &zone.encode_component()).unwrap();
    entity
}

fn node_world(server: bool) -> World {
    let mut world = World::new();
    world.insert_resource(NodeComponentRegistry::new());
    world.insert_resource(test_registry());
    if server {
        world.insert_resource(AssetServer::new());
    }
    install_zones(&mut world);
    world
}

#[test]
fn a_zone_read_from_a_node_file_starts_its_profile_through_the_asset_server() {
    let mut world = node_world(true);
    let id = AssetId::new();
    world
        .resource::<AssetServer>()
        .load_from_bytes::<ZoneProfile>(id, &baked(0.5));
    hydrate(
        &mut world,
        &Zone3D {
            profile: Handle::new(id),
            ..Zone3D::default()
        },
    );
    assert_eq!(density_at(&mut world, Vec3::ZERO), 0.5);
}

#[test]
fn a_zone2d_read_from_a_node_file_starts_its_profile_through_the_asset_server() {
    let mut world = node_world(true);
    let id = AssetId::new();
    world
        .resource::<AssetServer>()
        .load_from_bytes::<ZoneProfile>(id, &baked(0.5));
    hydrate(
        &mut world,
        &Zone2D {
            profile: Handle::new(id),
            ..Zone2D::default()
        },
    );
    prepare_zones(&mut world);
    let registry = world.resource::<ZoneOverrideRegistry>().clone();
    let fog_type = binding::<Fog>(&registry);
    assert_eq!(
        evaluate_zones_2d(&world, glam::Vec2::ZERO, ZoneLayerMask::ALL, &fog_type, base())
            .unwrap()
            .density
            .value,
        0.5
    );
}

#[test]
fn a_zone_without_a_profile_or_a_server_keeps_its_decoded_handle() {
    let mut world = node_world(true);
    let entity = hydrate(&mut world, &Zone3D::default());
    assert_eq!(
        world.get_component::<Zone3D>(entity).unwrap().profile.state(),
        AssetState::NotLoaded
    );
    assert!(
        world
            .resource::<AssetServer>()
            .get_handle::<ZoneProfile>(AssetId::NIL)
            .is_none()
    );
    let mut world = node_world(false);
    let id = AssetId::new();
    let entity = hydrate(
        &mut world,
        &Zone3D {
            profile: Handle::new(id),
            ..Zone3D::default()
        },
    );
    let zone = world.get_component::<Zone3D>(entity).unwrap();
    assert_eq!(zone.profile.id(), id);
    assert_eq!(zone.profile.state(), AssetState::NotLoaded);
}
