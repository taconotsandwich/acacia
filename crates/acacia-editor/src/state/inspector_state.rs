use acacia_api_desc::ComponentDescriptor;

use super::diagnostics::{component_descriptor_matches_name, editor_diagnostics_for_nodes};
use super::inspector::{InspectorSection, SectionKind, group_fields_into_sections};
use super::snapshot::{EditorDirtyState, EditorPanelSnapshot};
use super::value_format::{
    format_f32_lossless, format_quat_lossless, format_vec2_lossless, format_vec3_lossless,
};
use super::{EditorState, Node, NodeDimension, SelectionState, transform_section_title};

impl EditorState {
    pub(crate) fn inspector_target_id(&self) -> String {
        if self.project_settings_target {
            return String::new();
        }
        let target = self.inspector_target();
        if !target.node_id.is_empty() {
            target.node_id
        } else {
            target.asset_id
        }
    }

    pub fn snapshot(&self) -> EditorPanelSnapshot {
        let dirty_state = EditorDirtyState {
            world: self.has_unsaved_world_changes(),
            asset_registry: self.assets != self.saved_assets,
            project_settings: self.project_settings_dirty,
            scripts: self.scripts_dirty,
        };
        let inspector_target = self.inspector_target();
        let inspector_target_id = self.inspector_target_id();
        let inspector_target_type = if self.project_settings_target {
            "project-settings"
        } else if !inspector_target.node_id.is_empty() {
            "node"
        } else if !inspector_target.asset_id.is_empty() {
            "asset"
        } else {
            "none"
        };
        let inspector_selection_count = if inspector_target_type == "node" {
            if self.inspector_locked() {
                1
            } else {
                self.selected_node_ids.len()
            }
        } else {
            0
        };
        let component_descriptors = self
            .component_manifest
            .as_ref()
            .map(|manifest| manifest.components.clone())
            .unwrap_or_default();
        let mut data_asset_types = self.data_asset_type_names.clone();
        let render_texture_type = "RenderTextureAsset";
        if component_descriptors.iter().flat_map(|component| &component.fields).any(|field| {
            matches!(&field.ty, acacia_api_desc::FieldType::AssetRef { asset_type: Some(asset_type) }
                if asset_type.key.as_str() == render_texture_type)
        }) && !data_asset_types.iter().any(|name| name == render_texture_type) {
            data_asset_types.push(render_texture_type.to_string());
        }
        let mut diagnostics = editor_diagnostics_for_nodes(
            &self.expanded_nodes,
            self.component_manifest
                .as_ref()
                .map(|manifest| manifest.components.as_slice()),
            &self.script_behaviors,
            self.script_behavior_discovery_error.as_deref(),
        );
        diagnostics.extend(self.asset_import_diagnostics().cloned());
        let inspector_sections = self.inspector_sections_for_target(&inspector_target);
        EditorPanelSnapshot {
            presentation: crate::presentation::EditorPresentation::default(),
            log_panel: crate::presentation::activity::LogPanel::default(),
            project_name: self.project_name.clone(),
            project_path: self.project_path.clone(),
            nodes: self.expanded_nodes.clone(),
            inspector_fields: inspector_sections
                .iter()
                .flat_map(|section| section.fields.iter().cloned())
                .collect(),
            assets: self.assets.to_vec(),
            camera_renderer_defaults: self.camera_renderer_defaults(),
            component_descriptors,
            script_behaviors: self.script_behaviors.clone(),
            script_behavior_discovery_error: self.script_behavior_discovery_error.clone(),
            data_asset_types,
            console_entries: self.console_entries.clone(),
            console_first_sequence: self.console_first_sequence,
            component_manifest_available: self.component_manifest.is_some(),
            diagnostics,
            selected_node_id: self.selected_node_id.clone(),
            selected_node_ids: self.selected_node_ids.clone(),
            selected_node_name: self
                .expanded_nodes
                .iter()
                .find(|node| node.id == self.selected_node_id)
                .map(|node| node.name.clone())
                .unwrap_or_default(),
            // The selected-node transform readout mirrors what the inspector
            // shows for the node's kind: a 2D node reports its native
            // `transform_2d` (2-channel position/scale, scalar radians rotation);
            // a 3D node reports the `vec3`/`quat` 3D fields; a general node has no
            // transform and reports empty. This keeps the headless `inspect`
            // readout coherent for 2D nodes (the wire `GetTransform` route keeps
            // its 3D shape separately).
            selected_node_position: self
                .expanded_nodes
                .iter()
                .find(|node| node.id == self.selected_node_id)
                .map(|node| match node.dimension {
                    NodeDimension::General => String::new(),
                    NodeDimension::D2 => {
                        format_vec2_lossless(node.transform_2d.clone().unwrap_or_default().position)
                    }
                    NodeDimension::D3 => format_vec3_lossless(node.position),
                })
                .unwrap_or_default(),
            selected_node_rotation: self
                .expanded_nodes
                .iter()
                .find(|node| node.id == self.selected_node_id)
                .map(|node| match node.dimension {
                    NodeDimension::General => String::new(),
                    NodeDimension::D2 => {
                        format_f32_lossless(node.transform_2d.clone().unwrap_or_default().rotation)
                    }
                    NodeDimension::D3 => format_quat_lossless(node.rotation),
                })
                .unwrap_or_default(),
            selected_node_scale: self
                .expanded_nodes
                .iter()
                .find(|node| node.id == self.selected_node_id)
                .map(|node| match node.dimension {
                    NodeDimension::General => String::new(),
                    NodeDimension::D2 => {
                        format_vec2_lossless(node.transform_2d.clone().unwrap_or_default().scale)
                    }
                    NodeDimension::D3 => format_vec3_lossless(node.scale),
                })
                .unwrap_or_default(),
            selected_asset_id: self.selected_asset_id.clone(),
            inspector_target_id,
            inspector_target_type: inspector_target_type.to_string(),
            inspector_selection_count,
            inspector_locked: self.inspector_locked(),
            inspector_debug: self.inspector_debug,
            asset_browser_folder: self.asset_browser_folder.clone(),
            active_tool: self.active_tool.clone(),
            tools: self
                .tools
                .for_selection(|target| self.selection_holds(target)),
            viewport_status: self.viewport_status.clone(),
            is_world_dirty: dirty_state.world,
            is_asset_registry_dirty: dirty_state.asset_registry,
            is_project_settings_dirty: dirty_state.project_settings,
            are_scripts_dirty: dirty_state.scripts,
            is_project_dirty: dirty_state.any(),
            dirty_state,
            can_save_world: self.world_document.is_some(),
            can_undo: self.history.can_undo(),
            instance_baselines: self
                .expansion
                .iter()
                .map(|(id, meta)| (id.clone(), meta.source_baseline_components.clone()))
                .collect(),
            inspector_sections,
            collapsed_sections: self.collapsed_sections.clone(),
            selected_is_node_instance: self.expansion.contains_key(&inspector_target.node_id),
            selected_node_asset_path: self
                .expansion
                .get(&inspector_target.node_id)
                .map(|meta| meta.source_path.clone()),
            // The state owns no job queue; the session overrides this with the
            // live jobs in `EditorSession::snapshot`.
            jobs: Vec::new(),
            component_editor_guis: Vec::new(),
            script_reload_state: crate::session::ScriptReloadState::Idle,
            script_change_policy: crate::session::ScriptChangePolicy::ReloadAndContinue,
            // Reading the selected timeline's source needs the project dir, which
            // only the session has; it overrides this in `EditorSession::snapshot`.
            timeline_panel: None,
            timeline_selection: crate::presentation::timeline::TimelineSelection::default(),
            // Same for the selected animation clip source.
            animation_panel: None,
            animation_selection: crate::presentation::animation::AnimationSelection::default(),
            animation_preview: None,
            #[cfg(feature = "editor-package-acacia-animation3d")]
            retarget_panel: None,
            #[cfg(all(
                feature = "editor-package-acacia-animation3d",
                feature = "editor-package-acacia-graph"
            ))]
            ik_panel: None,
            #[cfg(feature = "editor-package-acacia-animation3d")]
            clip_preview: None,
            clip_source: None,
            timeline_preview: None,
            #[cfg(feature = "editor-package-acacia-animation3d")]
            montage_panel: None,
            #[cfg(feature = "editor-package-acacia-animation3d")]
            motion_database_panel: None,
            #[cfg(feature = "editor-package-acacia-animation3d")]
            pose_preview: None,
            #[cfg(feature = "editor-package-acacia-animation3d")]
            pose_mask: None,
            skeleton_inspection: None,
            inspector_skeleton_inspection: None,
            can_redo: self.history.can_redo(),
            undo_label: self.history.undo_label().unwrap_or_default().to_string(),
            redo_label: self.history.redo_label().unwrap_or_default().to_string(),
            world_document_path: self.world_document_path().map(str::to_string),
            world_document_name: self.world_document_name().map(str::to_string),
            // The state owns no play session, script reload lock, console
            // policy or package refresh recovery;
            // the session overrides all of these in `EditorSession::snapshot`.
            play_session_state: crate::play::PlaySessionState::Stopped,
            script_reload_locked: false,
            console_collapse_enabled: false,
            package_refresh_recovery_pending: false,
            package_refresh_recovery_message: String::new(),
            // The state owns no play session, launcher, import service, project
            // manifest or Graph authoring session either; the session overrides
            // all of these in `EditorSession::snapshot`.
            play_nodes: None,
            play_cursor: None,
            play_text_input: None,
            play_input_state: Default::default(),
            play_input_error: None,
            play_input_trace_paused: false,
            recent_projects: Vec::new(),
            player_window_size: {
                let player = acacia_app::PlayerConfig::default();
                (player.default_width, player.default_height)
            },
            asset_importers: Err(String::new()),
            #[cfg(feature = "editor-package-acacia-graph")]
            graph_editor: None,
            #[cfg(feature = "editor-package-acacia-graph")]
            graph_node_create_options: Vec::new(),
            #[cfg(feature = "editor-package-acacia-graph")]
            graph_templates: Vec::new(),
            // Reference field values are the one query fact the state owns: the
            // field-map layouts behind them never leave it.
            component_reference_values: self.component_reference_values(),
        }
    }

    /// The Inspector target's rows grouped into collapsible sections. World
    /// nodes include Node/Transform/component/script sections; assets use their
    /// registry/import metadata sections.
    fn current_inspector_sections(&self) -> Vec<InspectorSection> {
        self.inspector_sections_for_target(&self.inspector_target())
    }

    fn inspector_sections_for_target(&self, target: &SelectionState) -> Vec<InspectorSection> {
        if self.project_settings_target {
            return self.settings_inspector_sections();
        }

        if let Some(node) = self
            .expanded_nodes
            .iter()
            .find(|node| node.id == target.node_id)
        {
            return self.node_inspector_sections(node);
        }

        if let Some(asset) = self.assets.iter().find(|asset| asset.id == target.asset_id) {
            return group_fields_into_sections(
                asset.inspector_fields.clone(),
                &self.collapsed_sections,
            );
        }

        Vec::new()
    }

    /// Show `node`, the running node the Inspector targets, in place of the
    /// authored one.
    pub fn show_live_node(&self, snapshot: &mut EditorPanelSnapshot, node: &Node) {
        let sections = self.node_inspector_sections(node);
        snapshot.inspector_fields = sections
            .iter()
            .flat_map(|section| section.fields.iter().cloned())
            .collect();
        snapshot.inspector_sections = sections;
    }

    /// A world node's rows grouped into its Node, Transform, component and
    /// script sections.
    fn node_inspector_sections(&self, node: &Node) -> Vec<InspectorSection> {
        let mut sections =
            group_fields_into_sections(node.inspector_fields.clone(), &self.collapsed_sections);
        sections.extend(self.component_inspector_sections(node));
        sections.extend(group_fields_into_sections(
            self.script_inspector_fields(node),
            &self.collapsed_sections,
        ));
        for section in &mut sections {
            let descriptor = match section.kind {
                SectionKind::Transform => match node.dimension {
                    NodeDimension::D2 => self.find_component_descriptor("acacia.core.Transform2D"),
                    NodeDimension::D3 => self.find_component_descriptor("acacia.core.Transform3D"),
                    NodeDimension::General => None,
                },
                SectionKind::Component => self.find_component_descriptor(&section.component),
                SectionKind::Script => self
                    .find_script_behavior(&section.component)
                    .map(|behavior| &behavior.descriptor),
                SectionKind::Intrinsic => None,
            };
            if let Some(descriptor) = descriptor {
                section.icon.clone_from(&descriptor.icon);
                section.help_url.clone_from(&descriptor.help_url);
            }
            match section.kind {
                SectionKind::Transform => {
                    section.title = transform_section_title(node.dimension).to_string();
                }
                SectionKind::Script => {
                    section.enableable = true;
                    section.enabled = node.script_enabled(&section.component);
                }
                SectionKind::Component => {
                    section.enableable = descriptor.is_some_and(|descriptor| descriptor.enableable);
                    section.enabled = node
                        .components
                        .get(&section.component)
                        .and_then(acacia_binary::Value::as_table)
                        .map(acacia_node::component_table_enabled)
                        .unwrap_or(true);
                }
                SectionKind::Intrinsic => {}
            }
            if let Some(meta) = self.expansion.get(&node.id) {
                let baseline_enabled = match section.kind {
                    SectionKind::Component | SectionKind::Script => {
                        let owners = if section.kind == SectionKind::Script {
                            &meta.source_baseline_scripts
                        } else {
                            &meta.source_baseline_components
                        };
                        owners
                            .get(&section.component)
                            .and_then(acacia_binary::Value::as_table)
                            .map(acacia_node::component_table_enabled)
                    }
                    SectionKind::Intrinsic | SectionKind::Transform => None,
                };
                section.is_modified |=
                    baseline_enabled.is_some_and(|enabled| enabled != section.enabled);
            }
        }
        sections
    }

    /// Toggle a section's collapsed state (pure UI state, not undoable). A
    /// settings page's header opens the page, or leaves it when it is open.
    pub fn toggle_section_fold(&mut self, fold_key: &str) {
        if self.toggle_settings_page(fold_key) {
            return;
        }
        if !self.collapsed_sections.remove(fold_key) {
            self.collapsed_sections.insert(fold_key.to_string());
        }
    }

    /// Collapse or expand every section of the selected node. Collapsing
    /// them leaves the open settings page.
    pub fn set_all_sections_folded(&mut self, collapsed: bool) {
        if !collapsed {
            self.collapsed_sections.clear();
            return;
        }
        self.settings_page = None;
        for section in self.current_inspector_sections() {
            self.collapsed_sections.insert(section.fold_key);
        }
    }

    pub(super) fn find_component_descriptor(&self, name: &str) -> Option<&ComponentDescriptor> {
        self.component_manifest
            .as_ref()?
            .components
            .iter()
            .find(|descriptor| component_descriptor_matches_name(descriptor, name))
    }
}
