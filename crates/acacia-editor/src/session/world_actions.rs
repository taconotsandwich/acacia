use super::{EditorCommandResult, EditorRefreshHint, EditorSession};
use crate::state::{AssetEntry, ConsoleEntry};

#[derive(Clone, Copy, Debug)]
pub enum WorldAssetTarget<'a> {
    Hierarchy { parent: Option<&'a str> },
    Viewport { position: [f32; 3] },
}

impl EditorSession {
    pub fn instantiate_selected_node_asset(&mut self) -> EditorCommandResult {
        let snapshot = self.snapshot();
        if !snapshot.assets.iter().any(|asset| {
            asset.id == snapshot.selected_asset_id && asset.kind == "acacia.node.nodeasset"
        }) {
            return EditorCommandResult::no_op(
                "Select a node asset to instantiate.",
                "world",
                Vec::new(),
            );
        }
        let parent =
            (!snapshot.selected_node_id.is_empty()).then_some(snapshot.selected_node_id.as_str());
        self.drop_asset_into_world(
            &snapshot.selected_asset_id,
            WorldAssetTarget::Hierarchy { parent },
        )
    }

    pub fn drop_asset_into_world(
        &mut self,
        asset_id: &str,
        target: WorldAssetTarget<'_>,
    ) -> EditorCommandResult {
        let snapshot = self.snapshot();
        let Some(asset) = snapshot.assets.iter().find(|asset| asset.id == asset_id) else {
            return self.world_drop_warning("Dropped asset is no longer in the project.");
        };
        if let WorldAssetTarget::Hierarchy { parent } = target
            && asset.kind == "acacia.asset.script"
        {
            let Some(parent) = parent.filter(|parent| !parent.is_empty()) else {
                return self.world_drop_warning("Drop a script onto a node to attach it.");
            };
            let stem = std::path::Path::new(&asset.path)
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or_default();
            let Some(behavior) = snapshot
                .script_behaviors
                .iter()
                .find(|behavior| behavior.simple_name == stem)
            else {
                return self.world_drop_warning(
                    "Script is not compiled yet; run Build Scripts to attach it.",
                );
            };
            return self.attach_script_to_node(parent, &behavior.full_name);
        }
        match classify_world_asset_drop(&snapshot.assets, asset_id) {
            WorldAssetDrop::InstantiateNode(path) => {
                let created = match target {
                    WorldAssetTarget::Hierarchy { parent } => {
                        self.instantiate_node_asset(&path, parent.map(str::to_owned))
                    }
                    WorldAssetTarget::Viewport { position } => {
                        self.instantiate_node_asset_at(&path, None, position)
                    }
                };
                match created {
                    Ok(node) => {
                        let mut result = EditorCommandResult::succeeded(
                            format!("Instantiated node asset {path}."),
                            "world",
                            vec![
                                EditorRefreshHint::World,
                                EditorRefreshHint::Console,
                                EditorRefreshHint::History,
                            ],
                        );
                        result.extend_refresh(self.select_node(&node).refresh_hints);
                        result
                    }
                    Err(result) => result,
                }
            }
            WorldAssetDrop::MeshNode {
                asset_id,
                base_name,
            } => match target {
                WorldAssetTarget::Hierarchy { parent } => {
                    self.create_mesh_node_for_existing_asset(
                        &base_name,
                        &asset_id,
                        parent.map_or(
                            crate::state::NewNodeParent::TopLevel,
                            crate::state::NewNodeParent::Under,
                        ),
                    )
                    .0
                }
                WorldAssetTarget::Viewport { position } => {
                    self.create_mesh_node_for_existing_asset_at(&base_name, &asset_id, position)
                        .0
                }
            },
            WorldAssetDrop::Unsupported => self.world_drop_warning(match target {
                WorldAssetTarget::Hierarchy { .. } => {
                    "Only node or model assets can be dropped into the hierarchy."
                }
                WorldAssetTarget::Viewport { .. } => {
                    "Only node or model assets can be dropped into the viewport."
                }
            }),
        }
    }

    pub fn duplicate_node_selection(&mut self) -> EditorCommandResult {
        let ids = self.snapshot().selected_node_ids;
        self.duplicate_nodes(&ids.iter().map(String::as_str).collect::<Vec<_>>())
            .0
    }

    pub fn delete_node_selection(&mut self) -> EditorCommandResult {
        let ids = self.snapshot().selected_node_ids;
        self.delete_nodes(&ids.iter().map(String::as_str).collect::<Vec<_>>())
    }

    pub fn create_default_primitive_mesh_node(&mut self, shape: &str) -> EditorCommandResult {
        if !crate::project_capabilities::editor_package_capabilities_for_project(
            std::path::Path::new(self.project_path()),
        )
        .can_create_primitive_mesh
        {
            return self.world_drop_warning(
                "Primitive mesh node creation is unavailable: acacia-rendering3d is not enabled.",
            );
        }
        let base = crate::package::new_asset_template("primitive-mesh")
            .and_then(|provider| (provider.name)(self, shape))
            .unwrap_or_else(|| "Mesh".into());
        let name =
            crate::project_paths::unique_asset_stem(&self.snapshot().assets, "meshes", &base);
        self.create_primitive_mesh_node(shape, &name).0
    }

    fn world_drop_warning(&mut self, message: &str) -> EditorCommandResult {
        self.push_console_entry(ConsoleEntry::warn(message, "world"));
        EditorCommandResult::no_op(message, "world", vec![EditorRefreshHint::Console])
    }
}

/// The world action a dropped asset resolves to, derived purely from the project
/// asset entries. Missing-asset and `Script` handling stay in the session: a script
/// drop needs the compiled behavior table and only applies to hierarchy drops,
/// and a vanished asset keeps its own "no longer in the project" warning.
#[derive(Debug, Clone, PartialEq, Eq)]
enum WorldAssetDrop {
    /// Instantiate a node asset at this path. For a `Node` asset it is the asset's
    /// own path; for a model whose importer emitted a `<source>#node.acacia`
    /// sibling (the default after import) it is that fragment path, which the
    /// resolver reads from the import cache.
    InstantiateNode(String),
    /// A `Mesh`/`Model` asset with no `node.acacia` sibling (importer ran with
    /// generate_node=false, or a bare mesh asset): build a MeshFilter3D +
    /// MeshRenderer3D node referencing the dropped asset's own id. `base_name` is
    /// the asset's display name, auto-uniquified when the node is created.
    MeshNode { asset_id: String, base_name: String },
    /// The dropped asset is not droppable into the world. The caller emits its
    /// existing warning.
    Unsupported,
}

/// Classify a hierarchy/viewport asset drop for the world from the project asset
/// entries. Locked decision 6: the unified importer classifier reports `"acacia.asset.model"`
/// for fbx/gltf/glb/obj, but a stale build-layer entry may still say `"acacia.mesh.mesh"`, so
/// both are accepted. A model normally carries a `<source>#node.acacia` sibling
/// (both FBX and glTF emit it by default) and is instantiated as that node file;
/// only when the sibling is absent does it fall back to a bare mesh node.
fn classify_world_asset_drop(assets: &[AssetEntry], asset_id: &str) -> WorldAssetDrop {
    let Some(entry) = assets.iter().find(|asset| asset.id == asset_id) else {
        return WorldAssetDrop::Unsupported;
    };
    match entry.kind.as_str() {
        "acacia.node.nodeasset" => WorldAssetDrop::InstantiateNode(entry.path.clone()),
        "acacia.mesh.mesh" | "acacia.asset.model" => {
            let sibling = format!("{}#node.acacia", entry.path);
            if assets.iter().any(|asset| asset.path == sibling) {
                WorldAssetDrop::InstantiateNode(sibling)
            } else {
                WorldAssetDrop::MeshNode {
                    asset_id: entry.id.clone(),
                    base_name: entry.name.clone(),
                }
            }
        }
        _ => WorldAssetDrop::Unsupported,
    }
}

#[cfg(test)]
#[path = "../tests/session/world_actions.rs"]
mod tests;
