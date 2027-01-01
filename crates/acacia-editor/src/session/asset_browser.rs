use super::{EditorCommandResult, EditorCommandStatus, EditorRefreshHint, EditorSession};
use crate::asset_tree::join_asset_folder;
use crate::data_fields::data_type_label;
use crate::project_paths::{node_asset_stem, unique_asset_stem, unique_folder_name};

/// An asset creation gesture with the editor's default name and initial values.
/// Explicit-name authoring remains available through the individual asset commands.
#[derive(Clone, Copy, Debug)]
pub enum AssetCreation<'a> {
    Data(&'a str),
    Script,
    Material,
    SelectedNode,
    Template { kind: &'a str, template: &'a str },
    AnimationClip,
    SpriteClip,
    Timeline,
    Tween,
}

impl EditorSession {
    pub fn create_and_select_asset_folder(&mut self) -> EditorCommandResult {
        let parent = self.workspace.state.asset_browser_folder().to_owned();
        let name = unique_folder_name(self.assets(), &parent, "NewFolder");
        let folder = join_asset_folder(&parent, &name);
        let mut result = self.create_asset_folder(&parent, &name);
        if result.status != EditorCommandStatus::Failed {
            result.extend_refresh(self.set_asset_browser_folder(&folder).refresh_hints);
        }
        result
    }

    pub fn create_and_select_asset(&mut self, request: AssetCreation<'_>) -> EditorCommandResult {
        let state = &self.workspace.state;
        let selected_node = state.selected_node_id().to_owned();
        let node_name = node_asset_stem(state.selected_node().map_or("", |node| node.name.as_str()));
        let template_name;
        let (folder, base) = match request {
            AssetCreation::Data(type_name) => ("data", data_type_label(type_name)),
            AssetCreation::Script => ("scripts", "NewScript"),
            AssetCreation::Material => ("materials", "Material"),
            AssetCreation::SelectedNode => {
                if selected_node.is_empty() {
                    return EditorCommandResult::no_op("Select a node to save as an asset.", "assets", Vec::new());
                }
                ("node-assets", node_name.as_str())
            }
            AssetCreation::Template { kind, template } => {
                let Some(provider) = crate::package::new_asset_template(kind) else {
                    return EditorCommandResult::failed(
                        format!("This editor build does not include the '{kind}' asset provider."),
                        "assets",
                        super::EditorCommandErrorKind::State,
                        Vec::new(),
                    );
                };
                let Some(name) = (provider.name)(self, template) else {
                    return EditorCommandResult::failed(
                        format!("No loaded {kind} editor declares the template '{template}'."),
                        "assets",
                        super::EditorCommandErrorKind::Validation,
                        Vec::new(),
                    );
                };
                template_name = name;
                (provider.folder, template_name.as_str())
            }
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
        let name = unique_asset_stem(self.assets(), name_folder, base);
        let scope = self.workspace.state.begin_operation_scope(&format!("Create {name}"));
        let result = self.run_create_and_select_asset(request, folder, &selected_node, &name);
        let _ = self.workspace.state.end_operation_scope(scope);
        result
    }

    fn run_create_and_select_asset(
        &mut self,
        request: AssetCreation<'_>,
        folder: &str,
        selected_node: &str,
        name: &str,
    ) -> EditorCommandResult {
        let (result, asset_id) = match request {
            AssetCreation::Tween => {
                let Some(kind) = crate::package::new_asset("tween") else {
                    return EditorCommandResult::failed(
                        "This editor build does not include acacia-tweening.",
                        "assets",
                        super::EditorCommandErrorKind::State,
                        Vec::new(),
                    );
                };
                let (result, path) = (kind.create)(self, name);
                (result, path.and_then(|path| self.asset_id_for_path(&path)))
            }
            AssetCreation::Data(type_name) => self.create_data_asset(type_name, name),
            AssetCreation::Material => self.create_material(name, [1.0, 1.0, 1.0, 1.0]),
            AssetCreation::Script => {
                let (result, path) = self.create_script_asset(name);
                (result, path.and_then(|path| self.asset_id_for_path(&path)))
            }
            AssetCreation::SelectedNode => {
                let (result, path) = self.create_node_asset(selected_node, name);
                (result, path.and_then(|path| self.asset_id_for_path(&path)))
            }
            AssetCreation::Template { kind, template } => {
                let provider = crate::package::new_asset_template(kind).expect("validated asset provider");
                let (result, path) = (provider.create)(self, template, name);
                (result, path.and_then(|path| self.asset_id_for_path(&path)))
            }

            AssetCreation::AnimationClip => {
                let Some(kind) = crate::package::new_asset("animation-clip") else {
                    return EditorCommandResult::failed(
                        "This editor build does not include acacia-animation3d.",
                        "assets",
                        super::EditorCommandErrorKind::State,
                        Vec::new(),
                    );
                };
                let (result, path) = (kind.create)(self, name);
                (result, path.and_then(|path| self.asset_id_for_path(&path)))
            }
            AssetCreation::SpriteClip => {
                let Some(kind) = crate::package::new_asset("sprite-clip") else {
                    return EditorCommandResult::failed(
                        "This editor build does not include sprite clip authoring.",
                        "assets",
                        super::EditorCommandErrorKind::State,
                        Vec::new(),
                    );
                };
                let (result, path) = (kind.create)(self, name);
                (result, path.and_then(|path| self.asset_id_for_path(&path)))
            }
            AssetCreation::Timeline => {
                let Some(kind) = crate::package::new_asset("timeline") else {
                    return EditorCommandResult::failed(
                        "This editor build does not include acacia-timeline.",
                        "assets",
                        super::EditorCommandErrorKind::State,
                        Vec::new(),
                    );
                };
                let (result, path) = (kind.create)(self, name);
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

    pub(super) fn asset_id_for_path(&self, path: &str) -> Option<String> {
        self.assets()
            .iter()
            .find(|asset| asset.path == path)
            .map(|asset| asset.id.clone())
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
