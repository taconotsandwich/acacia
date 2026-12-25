use super::*;
use acacia_core::AssetId;

use crate::effect::{CURRENT_SCHEMA, EmitterShapeDesc, ModifierDesc, RenderMode, SubEmitterEventDesc};
use crate::value::ParticleValue;
use glam::Vec3;

fn bake(source: &str) -> Vec<u8> {
    let value = toml::from_str::<acacia_binary::Value>(source).expect("particle fixture parses");
    acacia_binary::binary_value::encode(&value).unwrap()
}

fn load(source: &str) -> (Result<ParticleEffect, AssetError>, LoadContext) {
    let mut ctx = LoadContext::new(AssetId::new());
    let bytes = bake(&format!("schema = {CURRENT_SCHEMA}\n{source}"));
    let result = ParticleEffectLoader.load(&bytes, &mut ctx);
    (result, ctx)
}

#[test]
fn loads_an_authored_effect_with_envelope_header() {
    // A realistic authored dust effect, including the `type = "..."`
    // envelope line that the document ignores.
    let (effect, ctx) = load(
        r#"
type = "acacia.vfx.particleeffect"

[lifecycle]
max_particles = 64

[emission]
rate_over_time = 0.0

[[emission.bursts]]
count = 24

[shape]
type = "Hemisphere"
radius = 0.35

[initial]
speed = { mode = "Range", min = 1.2, max = 3.0 }
lifetime = { mode = "Range", min = 0.55, max = 0.95 }

[[modifiers]]
type = "Gravity"
acceleration = [0.0, -9.81, 0.0]
"#,
    );
    let effect = effect.expect("authored dust effect should load");
    assert_eq!(effect.lifecycle.max_particles, 64);
    assert_eq!(effect.initial.speed, ParticleValue::range(1.2, 3.0));
    assert_eq!(effect.shape, EmitterShapeDesc::Hemisphere { radius: 0.35 });
    assert_eq!(effect.render.mode, RenderMode::Billboard);
    assert_eq!(effect.emission.bursts.len(), 1);
    assert_eq!(effect.emission.bursts[0].count, ParticleValue::Constant(24.0));
    assert!(matches!(
        &effect.modifiers[0],
        ModifierDesc::Gravity(gravity)
            if gravity.acceleration == ParticleValue::Constant(Vec3::new(0.0, -9.81, 0.0))
    ));
    // No texture referenced -> no dependencies recorded.
    assert!(ctx.dependencies.is_empty());
    assert!(effect.render.texture.is_nil());
}

#[test]
fn refuses_an_effect_with_validation_errors() {
    let (effect, _) = load(
        r#"

[initial]
speed = { mode = "Binding", parameter = "undeclared" }
"#,
    );
    match effect {
        Err(AssetError::Deserialize(message)) => {
            assert!(message.contains("initial.speed"), "{message}");
        }
        other => panic!("expected a validation failure, got {other:?}"),
    }
}

#[test]
fn refuses_unknown_keys_in_a_current_document() {
    let (effect, _) = load("spawn_rate = 1.0\n");
    assert!(matches!(effect, Err(AssetError::Deserialize(_))));
}

#[test]
fn registers_texture_as_dependency() {
    let texture_id = AssetId::new();
    let (effect, ctx) = load(&format!(
        r#"

[render]
texture = "{texture_id}"
"#,
    ));
    let effect = effect.expect("effect with texture should load");
    assert_eq!(effect.render.texture.id(), texture_id);
    assert_eq!(ctx.dependencies, vec![texture_id]);
}

#[test]
fn registers_sub_emitter_children_as_dependencies() {
    let texture_id = AssetId::new();
    let spark_id = AssetId::new();
    let smoke_id = AssetId::new();
    let (effect, ctx) = load(&format!(
        r#"

[render]
texture = "{texture_id}"

[[sub_emitters]]
event = "Collision"
effect = "{spark_id}"
count = 4

[[sub_emitters]]
event = "Death"
effect = "{smoke_id}"

[[sub_emitters]]
event = "Birth"
effect = "00000000-0000-0000-0000-000000000000"
"#,
    ));
    let effect = effect.expect("effect with sub-emitters should load");
    assert_eq!(effect.sub_emitters.len(), 3);
    assert_eq!(effect.sub_emitters[0].event, SubEmitterEventDesc::Collision);
    assert_eq!(effect.sub_emitters[0].effect.id(), spark_id);
    assert_eq!(effect.sub_emitters[0].count, 4);
    // An omitted count releases one particle per firing.
    assert_eq!(effect.sub_emitters[1].count, 1);
    // Texture and every non-nil child are dependencies; the nil child is an
    // authoring hole, not something to chase through the asset server.
    assert_eq!(ctx.dependencies, vec![texture_id, spark_id, smoke_id]);
}

#[test]
fn invalid_binary_yields_deserialize_error() {
    let mut ctx = LoadContext::new(AssetId::new());
    let result = ParticleEffectLoader.load(b"not an acacia binary value", &mut ctx);
    match result {
        Err(AssetError::Deserialize(_)) => {}
        other => panic!("expected Deserialize error, got: {other:?}"),
    }
}

#[test]
fn extensions_are_acaciadata() {
    assert_eq!(ParticleEffectLoader.extensions(), &["acaciadata"]);
}

#[test]
fn base_loader_ignores_render_and_shape_meshes() {
    let texture_id = AssetId::new();
    let render_mesh = AssetId::new();
    let shape_mesh = AssetId::new();
    let (effect, ctx) = load(&format!(
        r#"

[shape]
type = "MeshSurface"
mesh = "{shape_mesh}"

[render]
mode = "Mesh"
texture = "{texture_id}"
mesh = "{render_mesh}"
"#,
    ));
    let effect = effect.expect("effect with meshes should load");
    assert_eq!(effect.render.mode, RenderMode::Mesh);
    assert_eq!(effect.render.mesh.id(), render_mesh);
    assert_eq!(effect.shape.mesh().map(|m| m.id()), Some(shape_mesh));
    assert_eq!(ctx.dependencies, vec![texture_id]);
}

#[test]
fn world_loader_registers_render_and_shape_meshes_only_when_enabled() {
    let texture_id = AssetId::new();
    let sub_id = AssetId::new();
    let render_mesh = AssetId::new();
    let shape_mesh = AssetId::new();
    let bytes = bake(&format!(
        r#"
schema = {CURRENT_SCHEMA}

[shape]
type = "MeshSurface"
mesh = "{shape_mesh}"

[render]
mode = "Mesh"
texture = "{texture_id}"
mesh = "{render_mesh}"

[[sub_emitters]]
event = "Death"
effect = "{sub_id}"
"#,
    ));

    let mesh_dependencies = VfxMeshDependencies::new();
    let loader = mesh_dependencies.loader();
    assert_eq!(loader.extensions(), &["acaciadata"]);

    let mut disabled_ctx = LoadContext::new(AssetId::new());
    let effect = loader.load(&bytes, &mut disabled_ctx).expect("disabled load succeeds");
    assert_eq!(effect.render.mesh.id(), render_mesh);
    assert_eq!(disabled_ctx.dependencies, vec![texture_id, sub_id]);

    mesh_dependencies.enable();

    let mut enabled_ctx = LoadContext::new(AssetId::new());
    let effect = loader.load(&bytes, &mut enabled_ctx).expect("enabled load succeeds");
    assert_eq!(effect.render.mesh.id(), render_mesh);
    assert_eq!(
        enabled_ctx.dependencies,
        vec![texture_id, sub_id, render_mesh, shape_mesh]
    );
}

#[test]
fn world_loader_ignores_omitted_or_nil_meshes_when_enabled() {
    let mesh_dependencies = VfxMeshDependencies::new();
    mesh_dependencies.enable();
    let loader = mesh_dependencies.loader();

    let bytes = bake(&format!(
        r#"
schema = {CURRENT_SCHEMA}

[shape]
type = "MeshSurface"
mesh = "00000000-0000-0000-0000-000000000000"

[render]
mode = "Mesh"
"#,
    ));
    let mut ctx = LoadContext::new(AssetId::new());
    let effect = loader.load(&bytes, &mut ctx).expect("effect without mesh should load");
    assert!(effect.render.mesh.is_nil());
    assert!(ctx.dependencies.is_empty());
}

#[test]
fn build_particle_plugin_toggles_mesh_dependencies_from_world_mesh_source() {
    use acacia_app::App;
    use acacia_core::{Asset, AssetState};
    use acacia_loader::catalog::TOML_CATALOG_SCHEMA;
    use acacia_loader::{AssetServer, Bytes, BytesLoader, MemoryProvider, TomlCatalog};

    use crate::geometry::VfxGeometryVertex;
    use crate::mesh_source::{SurfaceSamples, VfxMeshSource};
    use crate::plugin::{VfxPlugin, build_particle_plugin};
    use crate::test_support::components::{TestCpuSystem, TestGpuSystem};

    fn dummy_geometry(
        _world: &acacia_ecs::world::World,
        _mesh: AssetId,
        _vertices: &mut Vec<VfxGeometryVertex>,
        _indices: &mut Vec<u32>,
    ) -> bool {
        false
    }

    fn dummy_samples(_server: &AssetServer, _mesh: AssetId) -> Option<Box<dyn SurfaceSamples>> {
        None
    }

    fn setup_2d(_world: &mut acacia_ecs::world::World) {}

    fn setup_3d(world: &mut acacia_ecs::world::World) {
        world.insert_resource(VfxMeshSource {
            geometry: dummy_geometry,
            samples: dummy_samples,
        });
    }

    fn register_descriptors(_registry: &mut acacia_node::NodeComponentRegistry) {}
    fn sim_cpu() {}
    fn sim_gpu() {}

    let render_mesh = AssetId::new();
    let shape_mesh = AssetId::new();
    let effect_bytes = bake(&format!(
        r#"
schema = {CURRENT_SCHEMA}

[shape]
type = "MeshSurface"
mesh = "{shape_mesh}"

[render]
mode = "Mesh"
mesh = "{render_mesh}"
"#,
    ));

    let run_app = |with_mesh_source: bool| -> Vec<AssetId> {
        let mut app = App::new();
        app.add_plugin(VfxPlugin);
        build_particle_plugin::<TestCpuSystem, TestGpuSystem, _, _, _, _>(
            &mut app,
            ("TestCpuSystem", "TestGpuSystem"),
            if with_mesh_source { setup_3d } else { setup_2d },
            register_descriptors,
            (sim_cpu, sim_gpu),
        );

        let effect_id = AssetId::new();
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
type_name = "{bytes_type}"
content_group = 1
offset = 0
compressed_size = 4
uncompressed_size = 4
keys = ["project://assets/render.bin"]

[[entries]]
asset_id = "{shape_mesh}"
type_name = "{bytes_type}"
content_group = 1
offset = 0
compressed_size = 4
uncompressed_size = 4
keys = ["project://assets/shape.bin"]
"#,
            effect_type = <ParticleEffect as Asset>::TYPE_NAME,
            effect_len = effect_bytes.len(),
            bytes_type = <Bytes as Asset>::TYPE_NAME,
        );

        {
            let mut server = app.world.resource_mut::<AssetServer>();
            server.register_loader(BytesLoader);
            server.add_catalog(TomlCatalog::from_toml(&catalog_toml).expect("valid catalog"));
            let mut provider = MemoryProvider::new();
            provider.insert(effect_id, effect_bytes.clone());
            provider.insert(render_mesh, vec![1, 2, 3, 4]);
            provider.insert(shape_mesh, vec![5, 6, 7, 8]);
            server.add_provider(provider);
        }

        let server = app.world.resource::<AssetServer>();
        let handle = server.load::<ParticleEffect>(effect_id);
        let start = std::time::Instant::now();
        while handle.state() == AssetState::Loading {
            assert!(
                start.elapsed() < std::time::Duration::from_secs(5),
                "timed out waiting for effect load"
            );
            server.process_dependencies();
            if handle.state() == AssetState::Loading {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
        assert_eq!(handle.state(), AssetState::Loaded);
        server.dependencies_of(effect_id)
    };

    assert_eq!(
        run_app(false),
        Vec::<AssetId>::new(),
        "2D-only world without VfxMeshSource must not register mesh dependencies"
    );

    let mut expected = vec![render_mesh, shape_mesh];
    expected.sort_by_key(ToString::to_string);
    assert_eq!(
        run_app(true),
        expected,
        "world with VfxMeshSource must register render and shape mesh dependencies"
    );
}
