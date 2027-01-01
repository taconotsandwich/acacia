//! What the material sync, the publishing and the override binding behind it
//! mark: nothing in a frame that stores no material, and the store whose
//! material loads, reloads or leaves.

use acacia_binary::binary_value;
use acacia_core::AssetRef;
use acacia_ecs::system::param::{Res, ResMut};
use acacia_ecs::{Entity, Resource};
use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_render::material::{MaterialInstanceLoader, MaterialProperty, MaterialPropertyKind, MaterialShaderLoader};
use acacia_render3d::engine::{
    MaterialBindingLayouts, MaterialOverrideIndex, MaterialOverridesState, apply_set, bind_material_overrides,
    check_set_uniform, install_material_overrides, property_check,
};
use acacia_render3d::{MaterialOverrides, MaterialPropertyKey};
use acacia_rhi::ShaderStages;
use acacia_shader::VariantKey;
use acacia_value::Value;
use std::collections::BTreeSet;

use super::*;
use crate::systems::{PublishedMaterials, publish_material_layouts};

/// What one frame of the chain marked.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Marks {
    builtin: bool,
    project: bool,
    published: bool,
    bound: bool,
}

const IDLE: Marks = Marks {
    builtin: false,
    project: false,
    published: false,
    bound: false,
};
const BUILTIN_STORED: Marks = Marks {
    builtin: true,
    published: true,
    ..IDLE
};
const PROJECT_STORED: Marks = Marks {
    project: true,
    published: true,
    ..IDLE
};

#[derive(Default)]
struct Seen(Marks);

impl Resource for Seen {}

fn look(
    builtin: Res<'_, MaterialStore>,
    project: Res<'_, AuthoredMaterialStore>,
    published: Res<'_, PublishedMaterials>,
    bound: Res<'_, MaterialOverrideIndex>,
    mut seen: ResMut<'_, Seen>,
) {
    seen.0 = Marks {
        builtin: builtin.is_changed(),
        project: project.is_changed(),
        published: published.is_changed(),
        bound: bound.is_changed(),
    };
}

/// Reads every shader asset as one of the same name.
struct NamedShaderLoader;

impl AssetLoader for NamedShaderLoader {
    type Asset = Shader;

    fn load(&self, _bytes: &[u8], _ctx: &mut LoadContext) -> Result<Shader, AssetError> {
        let key = VariantKey::new("project://marks", BTreeSet::new());
        Ok(acacia_shader::engine::new_shader(key))
    }

    fn extensions(&self) -> &[&str] {
        &["wgsl"]
    }
}

fn baked<T: serde::Serialize>(value: T) -> Vec<u8> {
    binary_value::encode(&acacia_binary::to_value(value).unwrap()).unwrap()
}

/// The frames of a world whose server serves one built-in and one project
/// material, neither of them drawn yet.
struct Scene {
    world: World,
    frame: Box<dyn FnMut(&mut World) -> Marks>,
    builtin: AssetId,
    project: AssetId,
    material_shader: AssetId,
    shader: AssetId,
}

impl Scene {
    fn new() -> Self {
        let (builtin, builtin_type, builtin_body) = emitted_material(MaterialPipelineKind::Pbr);
        let [project, material_shader, shader] = [(); 3].map(|()| AssetId::new());
        let assets = vec![
            (builtin, builtin_type, builtin_body),
            (
                project,
                MaterialInstance::TYPE_NAME.to_string(),
                instance_body(material_shader, 0.25),
            ),
            (
                material_shader,
                MaterialShader::TYPE_NAME.to_string(),
                shader_body(shader, &["glow"]),
            ),
            (shader, Shader::TYPE_NAME.to_string(), Vec::new()),
        ];
        let (mut server, _) = served(assets);
        server.register_loader(MaterialInstanceLoader);
        server.register_loader(MaterialShaderLoader);
        server.register_loader(NamedShaderLoader);
        let mut world = World::new();
        world.insert_resource(server);
        world.insert_resource(MaterialStore::new());
        world.register_component::<MeshRenderer>("MeshRenderer");
        world.register_component::<BillboardRenderer>("BillboardRenderer");
        world.register_component::<Decal>("Decal");
        install_material_overrides(&mut world);
        world.insert_resource(AuthoredMaterialStore::new());
        world.insert_resource(PublishedMaterials::default());
        world.insert_resource(Seen::default());
        let mut sync = sync_referenced_material_assets.into_system();
        let mut publish = publish_material_layouts.into_system();
        let mut look = look.into_system();
        sync.initialize(&mut world);
        publish.initialize(&mut world);
        look.initialize(&mut world);
        let mut scene = Self {
            world,
            frame: Box::new(move |world| {
                world.resource::<AssetServer>().process_dependencies();
                sync.run(world);
                publish.run(world);
                bind_material_overrides(world);
                look.run(world);
                world.resource::<Seen>().0
            }),
            builtin,
            project,
            material_shader,
            shader,
        };
        scene.frame();
        scene.settles();
        scene
    }

    /// A scene with one renderer of each material, both loaded.
    fn loaded() -> (Self, [Entity; 2]) {
        let mut scene = Self::new();
        let builtin = scene.spawn(scene.builtin);
        scene.frames_until(|scene| scene.stores_builtin());
        let project = scene.spawn(scene.project);
        scene.frames_until(|scene| scene.stores_project());
        scene.settles();
        (scene, [builtin, project])
    }

    fn frame(&mut self) -> Marks {
        (self.frame)(&mut self.world)
    }

    fn settles(&mut self) {
        for _ in 0..3 {
            assert_eq!(self.frame(), IDLE);
        }
    }

    /// Run frames until `done`, each before that marking no store, and return
    /// what the last one marked, the binding of the new renderer aside.
    fn frames_until(&mut self, done: impl Fn(&Self) -> bool) -> Marks {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        loop {
            let marks = Marks {
                bound: false,
                ..self.frame()
            };
            if done(self) {
                return marks;
            }
            assert_eq!(marks, IDLE, "a frame that waits for a load");
            assert!(std::time::Instant::now() < deadline, "the material loads");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    fn spawn(&mut self, material: AssetId) -> Entity {
        let entity = self.world.spawn();
        let renderer = MeshRenderer::default().with_material(MaterialId(material).into());
        self.world.insert(entity, renderer);
        entity
    }

    fn reload(&mut self, id: AssetId, body: &[u8]) {
        let server = self.world.resource::<AssetServer>();
        server.perform_reload(id, body).unwrap();
    }

    fn stores_builtin(&self) -> bool {
        let store = self.world.resource::<MaterialStore>();
        store.contains(MaterialId(self.builtin))
    }

    fn stores_project(&self) -> bool {
        let store = self.world.resource::<AuthoredMaterialStore>();
        store.contains(MaterialId(self.project))
    }

    /// The published value of the project material's `glow`.
    fn glow(&self) -> Option<f32> {
        let layouts = self.world.resource::<MaterialBindingLayouts>();
        let words = layouts.material_value(MaterialId(self.project), MaterialPropertyKey::new("glow"))?;
        Some(f32::from_bits(words[0]))
    }

    /// Override `glow` on `entity`, a renderer of the project material.
    fn override_glow(&mut self, entity: Entity, value: f32) {
        let (key, kind) = (MaterialPropertyKey::new("glow"), MaterialPropertyKind::Float);
        let property = {
            let layouts = self.world.resource::<MaterialBindingLayouts>();
            property_check(&layouts, MaterialId(self.project), key, kind).unwrap()
        };
        let mut overrides = self.world.get_component_mut::<MaterialOverrides>(entity).unwrap();
        let write = check_set_uniform(&overrides, property, key, kind, [value.to_bits(), 0, 0, 0]).unwrap();
        apply_set(&mut overrides, write);
    }

    /// How many overrides `entity` draws with the project material's layout.
    fn drawn_overrides(&mut self, entity: Entity) -> usize {
        let signature = {
            let layouts = self.world.resource::<MaterialBindingLayouts>();
            layouts.layout(MaterialId(self.project)).unwrap().signature()
        };
        let overrides = self.world.read_component::<MaterialOverrides>(entity).unwrap();
        MaterialOverridesState::of(overrides).drawn_entries(signature).len()
    }
}

fn instance_body(material_shader: AssetId, glow: f32) -> Vec<u8> {
    baked(acacia_render::engine::material_instance_from_data(
        acacia_render::engine::MaterialInstanceData {
            surface: None,
            shader: AssetRef::new(material_shader),
            shader_descriptor_digest: [3; 32],
            value_digest: [4; 32],
            uniform_words: vec![glow.to_bits(), 0, 0, 0],
            textures: Vec::new(),
        },
    ))
}

/// A material shader with one scalar property per name.
fn shader_body(shader: AssetId, names: &[&str]) -> Vec<u8> {
    let properties = names.iter().zip(0..).map(|(name, index)| {
        MaterialProperty::uniform(*name, MaterialPropertyKind::Float, index * 4, Value::from_f32(0.0))
    });
    baked(MaterialShader {
        schema: acacia_render::material::MATERIAL_SHADER_SCHEMA,
        shader: AssetRef::new(shader),
        abi_digest: [1; 32],
        interface_digest: [2; 32],
        descriptor_digest: [3; 32],
        uniform_size: 16,
        uniform_visibility: ShaderStages::FRAGMENT,
        properties: properties.collect(),
        samplers: Vec::new(),
        render: acacia_render::material::MaterialShaderRender::Passes { passes: Vec::new() },
    })
}

#[test]
fn an_idle_frame_marks_no_material_store_and_publishes_nothing() {
    let (mut scene, _) = Scene::loaded();
    scene.settles();
    assert!(scene.stores_builtin() && scene.stores_project());
}

#[test]
fn a_material_that_finishes_loading_marks_its_own_store_and_is_published() {
    let mut scene = Scene::new();
    scene.spawn(scene.builtin);
    assert_eq!(scene.frames_until(|scene| scene.stores_builtin()), BUILTIN_STORED);
    scene.settles();
    scene.spawn(scene.project);
    assert_eq!(scene.frames_until(|scene| scene.stores_project()), PROJECT_STORED);
    assert_eq!(scene.glow(), Some(0.25));
    scene.settles();
    assert_eq!(scene.world.resource::<MaterialBindingLayouts>().material_count(), 2);
}

#[test]
fn a_reload_of_any_part_of_a_project_material_marks_its_store_and_is_published() {
    let (mut scene, _) = Scene::loaded();
    let (material_shader, shader) = (scene.material_shader, scene.shader);
    for (part, body) in [
        (scene.project, instance_body(material_shader, 0.75)),
        (material_shader, shader_body(shader, &["glow", "haze"])),
        (shader, Vec::new()),
    ] {
        scene.reload(part, &body);
        assert_eq!(scene.frame(), PROJECT_STORED);
        assert_eq!(scene.glow(), Some(0.75));
        scene.settles();
    }
}

#[test]
fn a_material_many_renderers_share_is_stored_published_and_reloaded_once() {
    let mut scene = Scene::new();
    for _ in 0..4 {
        scene.spawn(scene.builtin);
    }
    assert_eq!(scene.frames_until(|scene| scene.stores_builtin()), BUILTIN_STORED);
    scene.settles();
    for _ in 0..4 {
        scene.spawn(scene.project);
    }
    assert_eq!(scene.frames_until(|scene| scene.stores_project()), PROJECT_STORED);
    scene.settles();

    scene.reload(scene.project, &instance_body(scene.material_shader, 0.75));
    assert_eq!(scene.frame(), PROJECT_STORED);
    assert_eq!(scene.glow(), Some(0.75));
    scene.settles();
}

#[test]
fn a_project_material_on_a_decal_loads_for_the_static_batch_that_names_it_too() {
    let mut scene = Scene::new();
    let entity = scene.world.spawn();
    scene.world.insert(entity, decal(scene.project));
    scene.frame();
    scene.settles();
    assert!(!scene.stores_project());

    insert_static_batch(&mut scene.world, scene.project);
    assert_eq!(scene.frames_until(|scene| scene.stores_project()), PROJECT_STORED);
    scene.settles();
}

#[test]
fn a_project_material_that_becomes_a_built_in_one_leaves_its_store() {
    let (mut scene, _) = Scene::loaded();
    let (_, type_name, body) = emitted_material(MaterialPipelineKind::Pbr);
    let material = scene.project;
    scene.world.insert_resource(served(vec![(material, type_name, body)]).0);
    assert!(scene.frame().project);
    assert!(!scene.stores_project());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while !scene.world.resource::<MaterialStore>().contains(MaterialId(material)) {
        assert!(!scene.frame().project);
        assert!(std::time::Instant::now() < deadline, "the built-in material loads");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    scene.frame();
    scene.settles();
}

#[test]
fn a_changed_override_set_is_bound_and_leaves_the_stores_alone() {
    let (mut scene, [_, entity]) = Scene::loaded();
    for value in [0.5, 1.0] {
        scene.override_glow(entity, value);
        assert_eq!(scene.frame(), Marks { bound: true, ..IDLE });
        assert_eq!(scene.drawn_overrides(entity), 1);
        scene.settles();
    }

    scene.reload(scene.material_shader, &shader_body(scene.shader, &["haze", "glow"]));
    assert_eq!(
        scene.frame(),
        Marks {
            bound: true,
            ..PROJECT_STORED
        }
    );
    assert_eq!(scene.drawn_overrides(entity), 0);
    scene.settles();
}

#[test]
fn the_last_renderer_of_a_project_material_takes_it_from_the_store() {
    let (mut scene, [_, first]) = Scene::loaded();
    let second = scene.spawn(scene.project);
    scene.frame();
    scene.settles();

    scene.world.despawn(first);
    assert_eq!(scene.frame(), Marks { bound: true, ..IDLE });
    assert!(scene.stores_project());
    scene.settles();

    scene.world.despawn(second);
    assert_eq!(
        scene.frame(),
        Marks {
            bound: true,
            ..PROJECT_STORED
        }
    );
    assert!(!scene.stores_project());
    assert_eq!(scene.glow(), None);
    scene.settles();
}

#[test]
fn a_material_nothing_can_load_marks_the_store_in_the_frame_that_reports_it() {
    let mut scene = Scene::new();
    let unknown = AssetId::new();
    scene.spawn(unknown);
    assert!(scene.frame().builtin);
    scene.settles();
    scene.spawn(unknown);
    let marks = scene.frame();
    assert_eq!((marks.builtin, marks.project, marks.published), (false, false, false));
    scene.settles();
}
