use super::*;
use acacia_loader::AssetServer;

#[test]
fn plugin_registers_emitter_components_and_asset_server() {
    let mut app = App::new();
    app.add_plugin(ParticlePlugin3D);
    // AssetServer is present for effect resolution.
    assert!(app.world.get_resource::<AssetServer>().is_some());
    // Components are registered (spawning + adding them does not panic).
    let e = app.world.spawn();
    {
        app.world.add_component(e, CpuParticleSystem3D::default());
        assert!(app.world.get_component::<CpuParticleSystem3D>(e).is_some());
        app.world.add_component(e, GpuParticleSystem3D::default());
        assert!(app.world.get_component::<GpuParticleSystem3D>(e).is_some());
    }
}

#[test]
fn plugin_registers_emitter_node_descriptors() {
    // ParticlePlugin3D must register node descriptors under the stable particle keys so
    // a saved scene can resolve the emitter components.
    use acacia_api_desc::DescriptorKey;
    use acacia_node::{NodeComponentRegistry, NodePlugin};

    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(ParticlePlugin3D);

    let registry = app
        .world
        .get_resource::<NodeComponentRegistry>()
        .expect("NodePlugin installs the registry");
    let resolves = |key: &str, name: &str| {
        let descriptor = registry
            .get_by_descriptor_key(&DescriptorKey::new(key).unwrap())
            .unwrap_or_else(|| panic!("{name} resolves by {key}"));
        assert_eq!(descriptor.name, name);
    };
    {
        resolves("acacia.particles3d.CpuParticleSystem3D", "CpuParticleSystem3D");
        resolves("acacia.particles3d.GpuParticleSystem3D", "GpuParticleSystem3D");
    }
}

#[test]
fn plugin_emitter_node_round_trip_preserves_authored_fields() {
    // A GpuParticleSystem3D saved to a node file and loaded back must preserve
    // its authored fields, and `auto_play = false` must rebuild a non-playing
    // (Stopped) runtime state through the `#[serde(from = ...Authored)]`
    // shadow (mirrors acacia-render's node round-trip test).
    use acacia_core::{AssetId, AssetRef};
    use acacia_ecs::transform3d::Transform3D;
    use acacia_node::{NodeComponentRegistry, NodeDimension, NodePlugin, load_node, save_node, to_toml_string};
    use uuid::Uuid;

    use acacia_vfx::ParticleSystemState;

    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(ParticlePlugin3D);

    let effect = AssetId::new();
    let entity = app.world.spawn();
    app.world.assign_id(entity);
    app.world.add_component(entity, NodeDimension::D3);
    app.world.add_component(entity, Transform3D::identity());
    let emitter = GpuParticleSystem3D::from_ref(AssetRef::new(effect))
        .with_seed(1234)
        .with_max_particles(777)
        .with_auto_play(false);
    app.world.add_component(entity, emitter);

    let registry = app.world.remove_resource::<NodeComponentRegistry>().unwrap();
    let node_file = save_node(&app.world, &registry, Uuid::new_v4(), "EmitterNode", &[entity])
        .expect("emitter component should save");
    let toml = to_toml_string(&node_file).expect("node file should serialize");

    let mut loaded_app = App::new();
    loaded_app.add_plugin(NodePlugin);
    loaded_app.add_plugin(ParticlePlugin3D);
    let loaded_registry = loaded_app.world.remove_resource::<NodeComponentRegistry>().unwrap();
    let load = load_node(&mut loaded_app.world, &loaded_registry, &toml).expect("emitter component should load");
    let loaded = load.root_entities[0];

    let parsed = loaded_app
        .world
        .get_component::<GpuParticleSystem3D>(loaded)
        .expect("emitter should load");
    assert_eq!(parsed.effect().id(), effect);
    assert_eq!(parsed.seed(), 1234);
    assert_eq!(parsed.max_particles(), 777);
    assert!(!parsed.auto_play());
    // auto_play = false -> runtime state rebuilt as Stopped, not Playing.
    assert!(!parsed.is_playing());
    assert_eq!(parsed.state(), ParticleSystemState::Stopped);
}

fn assert_app_loads_effect_mesh_dependencies(app: &mut App) {
    use acacia_core::{Asset, AssetId, AssetState};
    use acacia_loader::catalog::TOML_CATALOG_SCHEMA;
    use acacia_loader::{MemoryProvider, TomlCatalog};
    use acacia_mesh::{Mesh, MeshLoader, cube_mesh, encode_mesh};
    use acacia_vfx::{EmitterShapeDesc, MeshRef, ParticleEffect, RenderMode};

    let effect_id = AssetId::new();
    let render_mesh = AssetId::new();
    let shape_mesh = AssetId::new();

    let mut effect = ParticleEffect::default();
    *acacia_vfx::engine::effect::shape_mut(&mut effect) = EmitterShapeDesc::MeshSurface {
        mesh: MeshRef::new(shape_mesh),
    };
    let render = acacia_vfx::engine::effect::render_mut(&mut effect);
    render.mode = RenderMode::Mesh;
    render.mesh = MeshRef::new(render_mesh);
    let effect_bytes =
        acacia_binary::binary_value::encode(&acacia_binary::to_value(&effect).expect("effect encodes")).unwrap();
    let mesh_bytes = encode_mesh(&cube_mesh()).expect("mesh encodes");

    let catalog_toml = format!(
        r#"
schema = {TOML_CATALOG_SCHEMA}

[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{effect_id}"
type_name = "{effect_type}"
content_group = 1
offset = 0
compressed_size = {effect_len}
uncompressed_size = {effect_len}
keys = ["project://assets/effect.acaciadata"]

[[entries]]
asset_id = "{render_mesh}"
type_name = "{mesh_type}"
content_group = 1
offset = 0
compressed_size = {mesh_len}
uncompressed_size = {mesh_len}
keys = ["project://assets/render_mesh.acaciadata"]

[[entries]]
asset_id = "{shape_mesh}"
type_name = "{mesh_type}"
content_group = 1
offset = 0
compressed_size = {mesh_len}
uncompressed_size = {mesh_len}
keys = ["project://assets/shape_mesh.acaciadata"]
"#,
        effect_type = <ParticleEffect as Asset>::TYPE_NAME,
        effect_len = effect_bytes.len(),
        mesh_type = <Mesh as Asset>::TYPE_NAME,
        mesh_len = mesh_bytes.len(),
    );

    {
        let mut server = app.world.resource_mut::<AssetServer>();
        server.register_loader(MeshLoader);
        server.add_catalog(TomlCatalog::from_toml(&catalog_toml).expect("valid test catalog"));
        let mut provider = MemoryProvider::new();
        provider.insert(effect_id, effect_bytes);
        provider.insert(render_mesh, mesh_bytes.clone());
        provider.insert(shape_mesh, mesh_bytes);
        server.add_provider(provider);
    }

    let effect_handle = {
        let server = app.world.resource::<AssetServer>();
        let handle = server.load::<ParticleEffect>(effect_id);
        let start = std::time::Instant::now();
        while handle.state() == AssetState::Loading {
            assert!(
                start.elapsed() < std::time::Duration::from_secs(5),
                "timed out waiting for ParticleEffect and mesh dependencies to load"
            );
            server.process_dependencies();
            if handle.state() == AssetState::Loading {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
        handle
    };
    assert_eq!(effect_handle.state(), AssetState::Loaded);

    let server = app.world.resource::<AssetServer>();
    let mut expected_deps = vec![render_mesh, shape_mesh];
    expected_deps.sort_by_key(ToString::to_string);
    assert_eq!(
        server.dependencies_of(effect_id),
        expected_deps,
        "ParticleEffect load must register render_mesh and shape_mesh as dependencies"
    );
    let render_handle = server
        .get_handle::<Mesh>(render_mesh)
        .expect("render_mesh dependency must be loaded by AssetServer");
    assert_eq!(render_handle.state(), AssetState::Loaded);
    let shape_handle = server
        .get_handle::<Mesh>(shape_mesh)
        .expect("shape_mesh dependency must be loaded by AssetServer");
    assert_eq!(shape_handle.state(), AssetState::Loaded);
}

#[test]
fn plugin_loads_effect_render_and_shape_mesh_dependencies() {
    let mut app = App::new();
    app.add_plugin(ParticlePlugin3D);
    assert_app_loads_effect_mesh_dependencies(&mut app);
}

#[test]
fn plugin_after_vfx_plugin_loads_effect_render_and_shape_mesh_dependencies() {
    let mut app = App::new();
    app.add_plugin(acacia_vfx::VfxPlugin);
    app.add_plugin(ParticlePlugin3D);
    assert_app_loads_effect_mesh_dependencies(&mut app);
}
