//! Load a saved scene into a world with its meshes and materials.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;

use acacia_app::App;
use acacia_asset::{
    FailedLoad, ImportTarget, ProjectImportStore, ProjectNodeInstanceSourceResolver, ResolvedNodeInstanceSource,
};
use acacia_core::AssetId;
use acacia_ecs::Entity;
use acacia_light3d::LightPlugin3D;
use acacia_loader::ArtifactReader;
use acacia_material::MaterialStore;
use acacia_node::{
    NodeComponentRegistry, NodeError, NodeFile, NodeInstanceResolver, NodePlugin, canonicalize_node_components,
    expand_all_instances, load_node_file_into_world_with_sources, remap_expanded_component_references,
};
use acacia_render3d::components::{MeshFilter, MeshRenderer};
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
    acacia_spline::engine::install_splines(&mut app.world);
    app.add_plugin(LightPlugin3D);
    app.world.register_component::<MeshFilter>("MeshFilter");
    app.world.register_component::<MeshRenderer>("MeshRenderer");
    let mut registry = app.world.resource_mut::<NodeComponentRegistry>();
    acacia_render3d::mesh_filter_serde::register_mesh_filter_descriptor(&mut registry);
    acacia_render3d::mesh_renderer_serde::register_mesh_renderer_descriptor(&mut registry);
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
    let (mut expanded, instances) =
        expand_all_instances(file, &mut resolver).map_err(|error| match resolver.undecodable.take() {
            Some(failed) => SceneBakeError::Undecodable(failed),
            None => load_error("node instance")(error),
        })?;
    let mut app = bake_app();
    let (canonical, issues) = {
        let registry = app.world.resource::<NodeComponentRegistry>();
        remap_expanded_component_references(&mut expanded, &instances, &registry)
            .map_err(load_error("node instance"))?;
        canonicalize_node_components(&expanded, &registry)
    };
    let mut warnings: Vec<String> = issues.into_iter().map(|issue| format!("Skipped {issue}.")).collect();
    warnings.extend(instances.into_iter().flat_map(|meta| meta.warnings));
    let loaded = load_node_file_into_world_with_sources(&mut app.world, &canonical).map_err(load_error("scene"))?;
    app.world.propagate_transforms_3d();
    hydrate(&mut app, resolver.source.store())?;

    let node_names: HashMap<Uuid, &str> = canonical.nodes.iter().map(|node| (node.id, &*node.name)).collect();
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
/// unloaded: the bake reads base colours only. A mesh or material that does
/// not decode fails the load, since the bake would leave it out.
fn hydrate(app: &mut App, store: &ProjectImportStore) -> Result<(), SceneBakeError> {
    let artifacts = BakeArtifacts {
        store,
        target: ImportTarget::default(),
        failure: RefCell::new(None),
        undecodable: RefCell::new(None),
    };
    acacia_world_hydrate::hydrate_mesh_assets(&mut app.world, &artifacts);
    acacia_world_hydrate::hydrate_material_assets(&mut app.world, &artifacts, &NoTextures);
    if let Some(error) = artifacts.failure.into_inner() {
        return Err(SceneBakeError::SceneLoad(format!(
            "failed to read the project's imports: {error}"
        )));
    }
    match artifacts.undecodable.into_inner() {
        Some(failed) => Err(SceneBakeError::Undecodable(failed)),
        None => Ok(()),
    }
}

/// The imported meshes and materials of a bake, with the first that cannot be
/// read and the first that does not decode.
struct BakeArtifacts<'a> {
    store: &'a ProjectImportStore,
    target: ImportTarget,
    failure: RefCell<Option<String>>,
    undecodable: RefCell<Option<FailedLoad>>,
}

impl ArtifactReader for BakeArtifacts<'_> {
    fn read(&self, id: AssetId) -> Option<Vec<u8>> {
        self.store.read_output(&self.target, id).unwrap_or_else(|error| {
            self.failure.borrow_mut().get_or_insert(error.to_string());
            None
        })
    }

    fn undecodable(&self, id: AssetId, message: String) {
        let message = format!("the imported output of asset {id} does not decode: {message}");
        let failed = self.store.failed_load(&self.target, id, message);
        let mut undecodable = self.undecodable.borrow_mut();
        if undecodable.is_none() {
            *undecodable = failed;
        }
    }
}

/// No textures: the bake reads none.
struct NoTextures;

impl ArtifactReader for NoTextures {
    fn read(&self, _id: AssetId) -> Option<Vec<u8>> {
        None
    }

    fn undecodable(&self, _id: AssetId, _message: String) {}
}

fn load_error(what: &'static str) -> impl Fn(NodeError) -> SceneBakeError {
    move |error| SceneBakeError::SceneLoad(format!("{what} load failed: {error}"))
}

/// Resolves node instances against the project's imports, keeping the
/// imported instance that did not decode.
struct ProjectResolver {
    source: ProjectNodeInstanceSourceResolver,
    cache: HashMap<String, NodeFile>,
    undecodable: Option<FailedLoad>,
}

impl ProjectResolver {
    fn open(project: &Path) -> Result<Self, SceneBakeError> {
        let source = ProjectNodeInstanceSourceResolver::open(project, ImportTarget::default()).map_err(|error| {
            SceneBakeError::Read {
                path: project.to_path_buf(),
                error,
            }
        })?;
        Ok(Self {
            source,
            cache: HashMap::new(),
            undecodable: None,
        })
    }
}

impl NodeInstanceResolver for ProjectResolver {
    fn resolve(&mut self, path: &str) -> Result<NodeFile, NodeError> {
        if let Some(file) = self.cache.get(path) {
            return Ok(file.clone());
        }
        let file = match self.source.resolve(path).map_err(NodeError::IO)? {
            ResolvedNodeInstanceSource::AuthoredToml(source) => acacia_node::parse_node_file(&source)?,
            ResolvedNodeInstanceSource::ImportedPacked(bytes) => acacia_node::binary::read::read_binary(&bytes)
                .inspect_err(|error| {
                    let message = format!("node instance load failed: {error}");
                    self.undecodable = self.source.failed_load(path, message);
                })?,
        };
        self.cache.insert(path.to_string(), file.clone());
        Ok(file)
    }
}
