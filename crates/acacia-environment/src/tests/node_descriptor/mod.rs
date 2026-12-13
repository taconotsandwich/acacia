use acacia_ecs::World;

use super::*;

fn atmosphere_table() -> acacia_binary::Table {
    acacia_binary::to_value(Atmosphere::default())
        .expect("Atmosphere serializes")
        .as_table()
        .expect("Atmosphere serializes as a table")
        .clone()
}

fn deserialize(table: acacia_binary::Table) -> Result<Atmosphere, String> {
    let mut world = World::new();
    world.register_component::<Atmosphere>("Atmosphere");
    let mut registry = NodeComponentRegistry::new();
    register_atmosphere_descriptor(&mut registry);
    let descriptor = registry.get_by_name("Atmosphere").unwrap();

    let entity = world.spawn();
    (descriptor.deserialize_fn)(&mut world, entity, &acacia_binary::Value::Table(table))
        .map_err(|error| error.to_string())?;
    let atmosphere = world.get_component::<Atmosphere>(entity).unwrap().clone();
    Ok(atmosphere)
}

#[test]
fn every_serialized_field_is_authored() {
    let mut registry = NodeComponentRegistry::new();
    register_atmosphere_descriptor(&mut registry);
    let descriptor = registry.get_by_name("Atmosphere").unwrap();

    let mut authored: Vec<&str> = descriptor
        .component_descriptor
        .fields
        .iter()
        .map(|field| field.name.as_str())
        .collect();
    let mut serialized: Vec<String> = atmosphere_table().keys().cloned().collect();
    authored.sort_unstable();
    serialized.sort_unstable();
    assert_eq!(authored, serialized);
    assert_eq!(
        descriptor.component_descriptor.dimension,
        desc::ComponentDimension::Requires3D
    );
}

#[test]
fn registering_twice_keeps_one_descriptor() {
    let mut registry = NodeComponentRegistry::new();
    register_atmosphere_descriptor(&mut registry);
    register_atmosphere_descriptor(&mut registry);

    assert!(registry.get_by_name("Atmosphere").is_some());
}

#[test]
fn an_authored_atmosphere_loads_through_its_descriptor() {
    let mut table = atmosphere_table();
    table.insert("haze".to_string(), acacia_binary::Value::Float(2.0));

    let atmosphere = deserialize(table).expect("a valid atmosphere loads");
    assert_eq!(
        atmosphere,
        Atmosphere {
            haze: 2.0,
            ..Atmosphere::default()
        }
    );
}

#[test]
fn an_authored_atmosphere_out_of_range_does_not_load() {
    let mut table = atmosphere_table();
    table.insert("planet_radius".to_string(), acacia_binary::Value::Float(-1.0));

    let error = deserialize(table).expect_err("a negative radius must not load");
    assert!(error.contains("planet_radius"), "{error}");
}

fn sky_cubemap_table(sky: &SkyCubemap) -> acacia_binary::Table {
    acacia_binary::to_value(sky)
        .expect("SkyCubemap serializes")
        .as_table()
        .expect("SkyCubemap serializes as a table")
        .clone()
}

fn dusk() -> SkyCubemap {
    let face = |name: &str| acacia_core::AssetId::from_stable_name(&format!("test://sky/{name}"));
    SkyCubemap {
        positive_x: face("px"),
        negative_x: face("nx"),
        positive_y: face("py"),
        negative_y: face("ny"),
        positive_z: face("pz"),
        negative_z: face("nz"),
        luminance: 2_500.0,
        rotation: 31.0,
    }
}

fn deserialize_sky(table: acacia_binary::Table) -> Result<SkyCubemap, String> {
    let mut world = World::new();
    world.register_component::<SkyCubemap>("SkyCubemap");
    let mut registry = NodeComponentRegistry::new();
    register_sky_cubemap_descriptor(&mut registry);
    let descriptor = registry.get_by_name("SkyCubemap").unwrap();

    let entity = world.spawn();
    (descriptor.deserialize_fn)(&mut world, entity, &acacia_binary::Value::Table(table))
        .map_err(|error| error.to_string())?;
    let sky = world.get_component::<SkyCubemap>(entity).unwrap().clone();
    Ok(sky)
}

#[test]
fn every_serialized_sky_field_is_authored_and_the_faces_are_textures() {
    let mut registry = NodeComponentRegistry::new();
    register_sky_cubemap_descriptor(&mut registry);
    register_sky_cubemap_descriptor(&mut registry);
    let descriptor = registry.get_by_name("SkyCubemap").unwrap();

    let mut authored: Vec<&str> = descriptor
        .component_descriptor
        .fields
        .iter()
        .map(|field| field.name.as_str())
        .collect();
    let mut serialized: Vec<String> = sky_cubemap_table(&SkyCubemap::default()).keys().cloned().collect();
    authored.sort_unstable();
    serialized.sort_unstable();
    assert_eq!(authored, serialized);
    assert_eq!(
        descriptor.component_descriptor.dimension,
        desc::ComponentDimension::Requires3D
    );

    let texture = desc::DescriptorKey::new("acacia.image.texture").unwrap();
    for field in &descriptor.component_descriptor.fields {
        if matches!(field.name.as_str(), "luminance" | "rotation") {
            assert_eq!(field.ty, desc::FieldType::F32);
            continue;
        }
        assert_eq!(
            field.ty,
            desc::FieldType::AssetRef {
                asset_type: Some(desc::DescriptorRef::new(texture.clone())),
            },
            "{} is a texture reference",
            field.name
        );
    }
}

#[test]
fn an_authored_sky_cubemap_loads_through_its_descriptor() {
    assert_eq!(deserialize_sky(sky_cubemap_table(&dusk())), Ok(dusk()));
}

#[test]
fn an_authored_sky_with_negative_luminance_does_not_load() {
    let mut table = sky_cubemap_table(&dusk());
    table.insert("luminance".to_string(), acacia_binary::Value::Float(-1.0));

    let error = deserialize_sky(table).expect_err("a negative luminance must not load");
    assert!(error.contains("luminance"), "{error}");
}

#[cfg(feature = "authoring")]
#[test]
fn every_registered_environment_descriptor_declares_an_editor_icon() {
    let mut app = acacia_app::App::new();
    app.add_resource(NodeComponentRegistry::new());
    app.add_plugin(crate::EnvironmentPlugin);
    let registry = app.world.resource::<NodeComponentRegistry>();

    let mut environment_names: Vec<&str> = registry
        .descriptors()
        .filter(|registration| {
            registration
                .component_descriptor
                .key
                .as_str()
                .starts_with("acacia.environment.")
        })
        .map(|registration| registration.name)
        .collect();
    environment_names.sort_unstable();
    assert_eq!(
        environment_names,
        ["Atmosphere", "SkyCubemap", "VolumetricClouds", "VolumetricFog"]
    );

    for registration in registry.descriptors() {
        let descriptor = &registration.component_descriptor;
        assert!(
            descriptor
                .icon
                .as_deref()
                .is_some_and(|icon| desc::EditorIcons::name(icon).is_some()),
            "environment descriptor '{}' must declare a known EditorIcons icon",
            descriptor.name
        );
        descriptor.validate().unwrap();
    }

    let fog = registry.get_by_name("VolumetricFog").unwrap();
    assert_eq!(fog.component_descriptor.icon.as_deref(), Some(desc::EditorIcons::SUN));
}
