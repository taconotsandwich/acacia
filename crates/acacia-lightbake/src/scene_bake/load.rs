//! Load a saved scene into a world with its meshes and materials.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;

use acacia_app::App;
use acacia_asset::{
    ImportTarget, ProjectImportStore, ProjectNodeInstanceSourceResolver, ResolvedNodeInstanceSource,
};
use acacia_core::AssetId;
use acacia_ecs::Entity;
use acacia_light3d::LightPlugin3D;
use acacia_material::MaterialStore;
use acacia_node::{
    canonicalize_node_components, expand_all_instances, load_node_file_into_world_with_sources,
    NodeComponentRegistry, NodeError, NodeFile, NodeInstanceResolver, NodePlugin,
};
use acacia_render3d::components::{MeshFilter3D, MeshRenderer3D};
use uuid::Uuid;

use super::SceneBakeError;

pub(crate) struct LoadedScene {
    pub app: App,
    /// The node each loaded entity came from.
    pub nodes: HashMap<Entity, Uuid>,
    /// Each node's name, for errors.
    pub names: HashMap<Entity, String>,
    pub warnings: Vec<String>,
}

/// A world that holds what a bake reads: transforms, lights, probe
/// volumes, mesh renderers and their materials.
pub(crate) fn bake_app() -> App {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(LightPlugin3D);
    app.world.register_component::<MeshFilter3D>("MeshFilter3D");
    app.world
        .register_component::<MeshRenderer3D>("MeshRenderer3D");
    let registry = app.world.resource_mut::<NodeComponentRegistry>();
    acacia_render3d::mesh_filter_serde::register_mesh_filter_descriptor(registry);
    acacia_render3d::mesh_renderer_serde::register_mesh_renderer_descriptor(registry);
    app.world.insert_resource(MaterialStore::new());
    app
}

pub(crate) fn load_scene(project: &Path, scene: &Path) -> Result<LoadedScene, SceneBakeError> {
    let source = std::fs::read_to_string(scene).map_err(|error| SceneBakeError::Read {
        path: scene.to_path_buf(),
        error,
    })?;
    let file = acacia_node::parse_node_file(&source).map_err(load_error("scene"))?;
    let mut resolver = ProjectResolver::open(project)?;
    let (expanded, instances) =
        expand_all_instances(file, &mut resolver).map_err(load_error("node instance"))?;
    let mut app = bake_app();
    let (canonical, issues) = {
        let registry = app.world.resource::<NodeComponentRegistry>();
        canonicalize_node_components(&expanded, &registry)
    };
    let mut warnings: Vec<String> = issues
        .into_iter()
        .map(|issue| format!("Skipped {issue}."))
        .collect();
    warnings.extend(instances.into_iter().flat_map(|meta| meta.warnings));
    let loaded = load_node_file_into_world_with_sources(&mut app.world, &canonical)
        .map_err(load_error("scene"))?;
    app.world.propagate_transforms_3d();
    hydrate(&mut app, resolver.source.store())?;

    let node_names: HashMap<Uuid, &str> = canonical
        .nodes
        .iter()
        .map(|node| (node.id, &*node.name))
        .collect();
    let mut nodes = HashMap::new();
    let mut names = HashMap::new();
    for (id, entity) in loaded.source_entities {
        nodes.insert(entity, id);
        let name = node_names
            .get(&id)
            .map_or_else(|| id.to_string(), |name| name.to_string());
        names.insert(entity, name);
    }
    Ok(LoadedScene {
        app,
        nodes,
        names,
        warnings,
    })
}

/// Give mesh renderers their imported meshes and materials. Textures stay
/// unloaded: the bake reads base colours only.
fn hydrate(app: &mut App, store: &ProjectImportStore) -> Result<(), SceneBakeError> {
    let target = ImportTarget::default();
    let failure = RefCell::new(None);
    let read = |id: AssetId| match store.read_output(&target, id) {
        Ok(bytes) => bytes,
        Err(error) => {
            failure.borrow_mut().get_or_insert(error.to_string());
            None
        }
    };
    acacia_world_hydrate::hydrate_mesh_assets(&mut app.world, read);
    acacia_world_hydrate::hydrate_material_assets(&mut app.world, read, |_| None);
    match failure.into_inner() {
        Some(error) => Err(SceneBakeError::Load(format!(
            "failed to read the project's imports: {error}"
        ))),
        None => Ok(()),
    }
}

fn load_error(what: &'static str) -> impl Fn(NodeError) -> SceneBakeError {
    move |error| SceneBakeError::Load(format!("{what} load failed: {error}"))
}

/// Resolves node instances against the project's imports.
struct ProjectResolver {
    source: ProjectNodeInstanceSourceResolver,
    cache: HashMap<String, NodeFile>,
}

impl ProjectResolver {
    fn open(project: &Path) -> Result<Self, SceneBakeError> {
        let source = ProjectNodeInstanceSourceResolver::open(project, ImportTarget::default())
            .map_err(|error| SceneBakeError::Read {
                path: project.to_path_buf(),
                error,
            })?;
        Ok(Self {
            source,
            cache: HashMap::new(),
        })
    }
}

impl NodeInstanceResolver for ProjectResolver {
    fn resolve(&mut self, path: &str) -> Result<NodeFile, NodeError> {
        if let Some(file) = self.cache.get(path) {
            return Ok(file.clone());
        }
        let file = match self.source.resolve(path).map_err(NodeError::Io)? {
            ResolvedNodeInstanceSource::AuthoredToml(source) => {
                acacia_node::parse_node_file(&source)?
            }
            ResolvedNodeInstanceSource::ImportedPacked(bytes) => {
                acacia_node::binary::read_binary(&bytes)?
            }
        };
        self.cache.insert(path.to_string(), file.clone());
        Ok(file)
    }
}
