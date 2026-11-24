use super::{EditorCommandResult, EditorCommandStatus, EditorRefreshHint, EditorSession};
use crate::asset_tree::join_asset_folder;
use crate::project_paths::{node_asset_stem, unique_asset_stem, unique_folder_name};

/// An asset creation gesture with the editor's default name and initial values.
/// Explicit-name authoring remains available through the individual asset commands.
#[derive(Clone, Copy, Debug)]
pub enum AssetCreation<'a> {
    Data(&'a str),
    Script,
    Material,
    PrimitiveMesh(&'a str),
    SelectedNode,
    /// A Graph from the template with this descriptor key.
    Graph(&'a str),
    UiDocument,
    AnimationClip,
    SpriteClip,
    Timeline,
    Tween,
}

impl EditorSession {
    pub fn create_and_select_asset_folder(&mut self) -> EditorCommandResult {
        let snapshot = self.snapshot();
        let parent = &snapshot.asset_browser_folder;
        let name = unique_folder_name(&snapshot.assets, parent, "NewFolder");
        let folder = join_asset_folder(parent, &name);
        let mut result = self.create_asset_folder(parent, &name);
        if result.status != EditorCommandStatus::Failed {
            result.extend_refresh(self.set_asset_browser_folder(&folder).refresh_hints);
        }
        result
    }

    pub fn create_and_select_asset(&mut self, request: AssetCreation<'_>) -> EditorCommandResult {
        let snapshot = self.snapshot();
        let node_name = node_asset_stem(&snapshot.selected_node_name);
        #[cfg(feature = "editor-package-acacia-graph")]
        let graph_base = match request {
            AssetCreation::Graph(template) => match self.graph_template(template) {
                Some(template) => template.display_name.replace(' ', ""),
                None => {
                    return EditorCommandResult::failed(
                        format!("No loaded graph editor declares the template '{template}'."),
                        "assets",
                        super::EditorCommandErrorKind::Validation,
                        Vec::new(),
                    );
                }
            },
            _ => String::new(),
        };
        #[cfg(not(feature = "editor-package-acacia-graph"))]
        let graph_base = String::new();
        let (folder, base) = match request {
            AssetCreation::Data(type_name) => ("data", type_name),
            AssetCreation::Script => ("scripts", "NewScript"),
            AssetCreation::Material => ("materials", "Material"),
            AssetCreation::PrimitiveMesh(shape) => ("meshes", primitive_mesh_name(shape)),
            AssetCreation::SelectedNode => {
                if snapshot.selected_node_id.is_empty() {
                    return EditorCommandResult::no_op(
                        "Select a node to save as an asset.",
                        "assets",
                        Vec::new(),
                    );
                }
                ("node-assets", node_name.as_str())
            }
            AssetCreation::Graph(_) => ("graphs", graph_base.as_str()),
            AssetCreation::UiDocument => ("ui", "UIDocument"),
            AssetCreation::AnimationClip => ("animations", "AnimationClip"),
            AssetCreation::SpriteClip => ("animations", "SpriteClip"),
            AssetCreation::Timeline => ("timelines", "Timeline"),
            AssetCreation::Tween => ("tweens", "Tween"),
        };
        let name_folder = if matches!(request, AssetCreation::Script) {
            "scripts/csharp"
        } else {
            folder
        };
        let name = unique_asset_stem(&snapshot.assets, name_folder, base);
        let (result, asset_id) = match request {
            #[cfg(not(feature = "editor-package-acacia-graph"))]
            AssetCreation::Graph(_) => {
                return EditorCommandResult::failed(
                    "This editor build does not include acacia-graph.",
                    "assets",
                    super::EditorCommandErrorKind::State,
                    Vec::new(),
                );
            }
            #[cfg(not(feature = "editor-package-acacia-ui"))]
            AssetCreation::UiDocument => {
                return EditorCommandResult::failed(
                    "This editor build does not include acacia-ui.",
                    "assets",
                    super::EditorCommandErrorKind::State,
                    Vec::new(),
                );
            }
            #[cfg(not(feature = "editor-package-acacia-animation3d"))]
            AssetCreation::AnimationClip => {
                return EditorCommandResult::failed(
                    "This editor build does not include acacia-animation3d.",
                    "assets",
                    super::EditorCommandErrorKind::State,
                    Vec::new(),
                );
            }
            #[cfg(not(all(
                feature = "editor-package-acacia-animation2d",
                feature = "editor-package-acacia-animation3d"
            )))]
            AssetCreation::SpriteClip => {
                return EditorCommandResult::failed(
                    "This editor build does not include sprite clip authoring.",
                    "assets",
                    super::EditorCommandErrorKind::State,
                    Vec::new(),
                );
            }
            #[cfg(not(feature = "editor-package-acacia-timeline"))]
            AssetCreation::Timeline => {
                return EditorCommandResult::failed(
                    "This editor build does not include acacia-timeline.",
                    "assets",
                    super::EditorCommandErrorKind::State,
                    Vec::new(),
                );
            }

            #[cfg(not(feature = "editor-package-acacia-tweening"))]
            AssetCreation::Tween => {
                return EditorCommandResult::failed(
                    "This editor build does not include acacia-tweening.",
                    "assets",
                    super::EditorCommandErrorKind::State,
                    Vec::new(),
                );
            }
            #[cfg(feature = "editor-package-acacia-tweening")]
            AssetCreation::Tween => {
                let (result, path) = self.create_tween(&name);
                (result, path.and_then(|path| self.asset_id_for_path(&path)))
            }
            AssetCreation::Data(type_name) => self.create_data_asset(type_name, &name),
            AssetCreation::Material => self.create_material(&name, [1.0, 1.0, 1.0, 1.0]),
            AssetCreation::PrimitiveMesh(shape) => self.create_primitive_mesh(shape, &name),
            AssetCreation::Script => {
                let result = self.create_script_asset(&name);
                let id = self.asset_id_for_path(&format!("assets/scripts/csharp/{name}.cs"));
                (result, id)
            }
            AssetCreation::SelectedNode => {
                let (result, path) = self.create_node_asset(&snapshot.selected_node_id, &name);
                (result, path.and_then(|path| self.asset_id_for_path(&path)))
            }
            #[cfg(feature = "editor-package-acacia-graph")]
            AssetCreation::Graph(template) => self.create_graph_from_template(template, &name),
            #[cfg(feature = "editor-package-acacia-ui")]
            AssetCreation::UiDocument => {
                let (result, path) = self.create_ui_document(&name);
                (result, path.and_then(|path| self.asset_id_for_path(&path)))
            }
            #[cfg(feature = "editor-package-acacia-animation3d")]
            AssetCreation::AnimationClip => {
                let (result, path) = self.create_animation_clip(&name, 1.0, 30.0);
                (result, path.and_then(|path| self.asset_id_for_path(&path)))
            }
            #[cfg(all(
                feature = "editor-package-acacia-animation2d",
                feature = "editor-package-acacia-animation3d"
            ))]
            AssetCreation::SpriteClip => {
                let (result, path) = self.create_sprite_clip(&name);
                (result, path.and_then(|path| self.asset_id_for_path(&path)))
            }
            #[cfg(feature = "editor-package-acacia-timeline")]
            AssetCreation::Timeline => {
                let (result, path) = self.create_timeline(&name, 5.0);
                (result, path.and_then(|path| self.asset_id_for_path(&path)))
            }
        };
        self.select_created_asset(result, folder, asset_id.as_deref())
    }

    fn select_created_asset(
        &mut self,
        mut result: EditorCommandResult,
        folder: &str,
        asset_id: Option<&str>,
    ) -> EditorCommandResult {
        if result.status == EditorCommandStatus::Failed {
            return result;
        }
        result.extend_refresh(self.set_asset_browser_folder(folder).refresh_hints);
        if let Some(id) = asset_id {
            result.extend_refresh(self.select_asset(id).refresh_hints);
        }
        result
    }

    fn asset_id_for_path(&self, path: &str) -> Option<String> {
        self.snapshot()
            .assets
            .into_iter()
            .find(|asset| asset.path == path)
            .map(|asset| asset.id)
    }
}

impl EditorCommandResult {
    pub fn extend_refresh(&mut self, hints: impl IntoIterator<Item = EditorRefreshHint>) {
        for hint in hints {
            if !self.refresh_hints.contains(&hint) {
                self.refresh_hints.push(hint);
            }
        }
    }
}

pub(super) fn primitive_mesh_name(shape: &str) -> &'static str {
    match shape {
        "cube" => "Cube",
        "sphere" => "Sphere",
        "plane" => "Plane",
        "capsule" => "Capsule",
        _ => "Mesh",
    }
}
