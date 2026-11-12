use acacia_binary::{Value, binary_value};
use acacia_loader::{AssetError, AssetLoader, AssetServer, HandleState, LoadContext};
use acacia_node::{NodeComponent, NodeComponentRegistry};

use super::*;
use crate::{Zone2D, ZoneOverrideRegistry, ZoneProfileLoader};

/// Parse an authored `.acaciadata` document the way the generic importer
/// does before it bakes it.
fn authored(source: &str) -> Value {
    toml::from_str(source).unwrap()
}

fn loader() -> ZoneProfileLoader {
    let mut registry = ZoneOverrideRegistry::default();
    registry.register::<Fog>();
    registry.register::<Wind>();
    registry.loader()
}

fn load(document: &Value) -> Result<ZoneProfile, AssetError> {
    loader().load(
        &binary_value::encode(document).unwrap(),
        &mut LoadContext::new(AssetId::new()),
    )
}

fn save(profile: &ZoneProfile) -> Value {
    profile.to_value().unwrap()
}

fn baked(density: f32) -> Vec<u8> {
    binary_value::encode(&save(&ZoneProfile::new().with(fog(density)))).unwrap()
}

fn partial_fog() -> Fog {
    Fog {
        density: ZoneValue::set(0.25),
        color: ZoneValue::inherit(Vec3::new(0.5, 0.25, 1.0)),
        enabled: ZoneValue::set(false),
    }
}

const PARTIAL_FOG: &str = r#"
type = "acacia.zone.zoneprofile"

[overrides."acacia.zone.tests.Fog"]
density = { overrides = true, value = 0.25 }
color = { overrides = false, value = [0.5, 0.25, 1.0] }
enabled = { overrides = true, value = false }
"#;

#[test]
fn a_profile_saves_each_parameter_under_its_override_type() {
    assert_eq!(
        save(&ZoneProfile::new().with(partial_fog())),
        authored(PARTIAL_FOG)
    );
}

#[test]
fn a_saved_profile_loads_back() {
    let wind = Wind {
        speed: ZoneValue::set(3.5),
    };
    let profile = ZoneProfile::new().with(partial_fog()).with(wind.clone());

    let loaded = load(&save(&profile)).unwrap();
    assert_eq!(loaded.get::<Fog>(), Some(&partial_fog()));
    assert_eq!(loaded.get::<Wind>(), Some(&wind));
    assert_eq!(save(&loaded), save(&profile));
}

#[test]
fn an_authored_profile_loads_with_left_out_parameters_at_their_default() {
    let loaded = load(&authored(
        r#"
type = "acacia.zone.zoneprofile"

[overrides."acacia.zone.tests.Fog"]
density = { overrides = true, value = 2 }
"#,
    ))
    .unwrap();

    let expected = Fog {
        density: ZoneValue::set(2.0),
        ..Fog::default()
    };
    assert_eq!(loaded.get::<Fog>(), Some(&expected));
    assert_eq!(loaded.get::<Wind>(), None);

    let empty = load(&authored(r#"type = "acacia.zone.zoneprofile""#)).unwrap();
    assert_eq!(empty.type_names().count(), 0);
}

#[test]
fn overrides_of_types_this_build_does_not_register_survive_a_save() {
    let document = authored(&format!(
        r#"{PARTIAL_FOG}
[overrides."acacia.zone.tests.Reverb"]
wet = {{ overrides = true, value = 0.5 }}
"#
    ));

    let loaded = load(&document).unwrap();
    assert_eq!(loaded.get::<Fog>(), Some(&partial_fog()));
    assert_eq!(
        loaded.type_names().collect::<Vec<_>>(),
        ["acacia.zone.tests.Fog", "acacia.zone.tests.Reverb"]
    );
    assert_eq!(save(&loaded), document);
}

#[test]
fn malformed_profiles_fail_to_load_with_the_reason() {
    let fog = |parameters: &str| {
        format!(
            "type = \"acacia.zone.zoneprofile\"\n\
             [overrides.\"acacia.zone.tests.Fog\"]\n{parameters}\n"
        )
    };
    let profile = |rest: &str| format!("type = \"acacia.zone.zoneprofile\"\n{rest}\n");
    let cases = [
        (
            "type = \"acacia.zone.other\"".to_string(),
            "a zone profile has type \"acacia.zone.other\", expected \"acacia.zone.zoneprofile\"",
        ),
        ("[overrides]".to_string(), "a zone profile names no type"),
        (
            profile("shape = \"Box\""),
            "a zone profile has an unknown key 'shape'",
        ),
        (
            profile("overrides = 3"),
            "a zone profile's overrides must be a table",
        ),
        (
            profile("overrides = { \"acacia.zone.tests.Fog\" = 3 }"),
            "override 'acacia.zone.tests.Fog' must be a table",
        ),
        (
            fog("thickness = { overrides = true, value = 1.0 }"),
            "override 'acacia.zone.tests.Fog' has no parameter 'thickness'",
        ),
        (
            fog("density = { overrides = true, value = \"thick\" }"),
            "override 'acacia.zone.tests.Fog' parameter 'density': ",
        ),
        (
            fog("density = { value = 0.5 }"),
            "override 'acacia.zone.tests.Fog' parameter 'density': missing field `overrides`",
        ),
        (
            fog("density = { overrides = true, value = 0.5, curve = 2 }"),
            "override 'acacia.zone.tests.Fog' parameter 'density': unknown field `curve`",
        ),
    ];
    for (source, expected) in cases {
        let error = load(&authored(&source)).unwrap_err().to_string();
        assert!(error.contains(expected), "{source}\n=> {error}");
    }

    let error = load(&Value::Integer(3)).unwrap_err().to_string();
    assert!(error.contains("a zone profile must be a table"), "{error}");
    assert!(
        loader()
            .load(b"not a profile", &mut LoadContext::new(AssetId::new()))
            .is_err()
    );
}

#[test]
fn a_reloaded_profile_reaches_the_next_evaluation() {
    let mut world = World::new();
    world.insert_resource(AssetServer::new());
    install(&mut world);
    // An override type registered after the loader was made still loads.
    register_zone_override::<Fog>(&mut world);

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
    assert_eq!(density_at(&world, Vec3::ZERO), 0.25);

    world
        .resource::<AssetServer>()
        .perform_reload(id, &baked(0.75))
        .unwrap();
    assert_eq!(density_at(&world, Vec3::ZERO), 0.75);

    // An edit that does not load leaves the last profile in place.
    assert!(
        world
            .resource::<AssetServer>()
            .perform_reload(id, b"not a profile")
            .is_err()
    );
    assert_eq!(density_at(&world, Vec3::ZERO), 0.75);
}

/// Decode `zone` onto a new entity the way a node file load does.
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
    if server {
        world.insert_resource(AssetServer::new());
    }
    install(&mut world);
    register_zone_override::<Fog>(&mut world);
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
    assert_eq!(density_at(&world, Vec3::ZERO), 0.5);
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
    let density = Zones::evaluate_2d(&world, glam::Vec2::ZERO, u32::MAX, base())
        .density
        .value;
    assert_eq!(density, 0.5);
}

#[test]
fn a_zone_without_a_profile_or_a_server_keeps_its_decoded_handle() {
    let mut world = node_world(true);
    let entity = hydrate(&mut world, &Zone3D::default());
    assert_eq!(
        world
            .get_component::<Zone3D>(entity)
            .unwrap()
            .profile
            .state(),
        HandleState::NotLoaded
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
    assert_eq!(zone.profile.state(), HandleState::NotLoaded);
}
