use std::collections::BTreeMap;

use acacia_tween::{TweenClip, TweenValueKind};

use crate::{
    project::{self, TweenPreviewAsset},
    session::{EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession},
    state::{EditorPanelSnapshot, InspectorField},
    tween_preview::{TweenPreviewBinding, TweenPreviewTarget},
};

pub(in crate::session) type PreviewBindings =
    BTreeMap<String, BTreeMap<String, TweenPreviewBinding>>;

impl EditorSession {
    pub fn tween_preview_request(
        &self,
        revision: &str,
    ) -> Result<(TweenClip, Vec<TweenPreviewBinding>), String> {
        if self.play_session_state().is_active() {
            return Err("End play mode before previewing a tween".into());
        }
        let asset = project::selected_tween_preview_asset(&self.workspace.state)
            .map_err(|error| error.to_string())?;
        if asset.revision != revision {
            return Err("The tween changed; use the refreshed preview controls".into());
        }
        let mut bindings = Vec::new();
        for (name, kind) in &asset.targets {
            let binding = self.preview_binding(&asset.asset_id, name, *kind);
            if !self.preview_binding_ready(&binding) {
                return Err(format!(
                    "Configure the preview binding '{name}' in Inspector"
                ));
            }
            bindings.push(binding);
        }
        Ok((asset.clip, bindings))
    }

    pub(in crate::session) fn fill_tween_preview(&self, snapshot: &mut EditorPanelSnapshot) {
        let Some(view) = snapshot
            .timeline_panel
            .as_mut()
            .filter(|view| view.is_tween)
        else {
            return;
        };
        let asset = match project::selected_tween_preview_asset(&self.workspace.state) {
            Ok(asset) => asset,
            Err(error) => {
                view.status_label = error.to_string();
                return;
            }
        };
        view.playback_enabled = !self.play_session_state().is_active()
            && asset.targets.iter().all(|(name, kind)| {
                self.preview_binding_ready(&self.preview_binding(&asset.asset_id, name, *kind))
            });
        if !view.playback_enabled {
            view.status_label =
                "Set preview bindings in Inspector; lanes use parent-local seconds".into();
        }
        if snapshot.inspector_target_type != "asset"
            || snapshot.inspector_target_id != asset.asset_id
        {
            return;
        }
        let fields = self.preview_fields(&asset);
        snapshot.inspector_fields.extend(fields.clone());
        if let Some(section) = snapshot
            .inspector_sections
            .iter_mut()
            .find(|section| section.title == "Tween")
        {
            section.fields.extend(fields);
        }
    }

    pub(in crate::session) fn set_tween_preview_field(
        &mut self,
        asset_id: &str,
        key: &str,
        value: &str,
    ) -> EditorCommandResult {
        let result = self.edit_preview_binding(asset_id, key, value);
        let hints = vec![EditorRefreshHint::Inspector, EditorRefreshHint::Assets];
        match result {
            Ok(()) => {
                EditorCommandResult::succeeded("Updated tween preview binding.", "tween", hints)
            }
            Err(error) => EditorCommandResult::failed(
                error,
                "tween",
                EditorCommandErrorKind::Validation,
                hints,
            ),
        }
    }

    fn preview_binding(
        &self,
        asset: &str,
        name: &str,
        kind: TweenValueKind,
    ) -> TweenPreviewBinding {
        self.tween_preview_bindings
            .get(asset)
            .and_then(|bindings| bindings.get(name))
            .filter(|binding| binding.target.kind() == kind)
            .cloned()
            .unwrap_or_else(|| TweenPreviewBinding {
                name: name.into(),
                node_id: String::new(),
                target: TweenPreviewTarget::choices(kind).remove(0),
            })
    }

    fn preview_binding_ready(&self, binding: &TweenPreviewBinding) -> bool {
        self.workspace
            .state
            .expanded_nodes()
            .iter()
            .any(|node| node.id == binding.node_id)
            && match &binding.target {
                TweenPreviewTarget::Transform(_) => true,
                TweenPreviewTarget::Component {
                    component, field, ..
                } => !component.trim().is_empty() && !field.trim().is_empty(),
            }
    }

    fn preview_fields(&self, asset: &TweenPreviewAsset) -> Vec<InspectorField> {
        let mut fields = Vec::new();
        for (index, (name, kind)) in asset.targets.iter().enumerate() {
            let binding = self.preview_binding(&asset.asset_id, name, *kind);
            let key = format!("tween-preview:{}:{index}", asset.revision);
            let row = |label: &str, path: &str, value: &str, widget: &str| {
                InspectorField::new("Tween", format!("Preview {name}: {label}"), value)
                    .editable_with_kind(&format!("{key}:{path}"), widget)
            };
            let mut node = row("Node", "node", &binding.node_id, "enum");
            node.value = self
                .workspace
                .state
                .expanded_nodes()
                .iter()
                .find(|node| node.id == binding.node_id)
                .map_or_else(
                    || "Unbound".into(),
                    |node| format!("{} ({})", node.name, node.id),
                );
            node.enum_variants.push("Unbound".into());
            for item in self.workspace.state.expanded_nodes() {
                node.enum_variants
                    .push(format!("{} ({})", item.name, item.id));
            }
            fields.push(node);
            let mut property = row("Target", "target", binding.target.label(), "enum");
            property.enum_variants = TweenPreviewTarget::choices(*kind)
                .iter()
                .map(|choice| choice.label().to_owned())
                .collect();
            fields.push(property);
            if let TweenPreviewTarget::Component {
                component, field, ..
            } = &binding.target
            {
                fields.push(row("Component", "component", component, "text"));
                fields.push(row("Field", "field", field, "text"));
            }
        }
        fields
    }

    fn edit_preview_binding(
        &mut self,
        asset_id: &str,
        key: &str,
        value: &str,
    ) -> Result<(), String> {
        if self.play_session_state().is_active() {
            return Err("End play mode before configuring tween preview".into());
        }
        let asset = project::selected_tween_preview_asset(&self.workspace.state)
            .map_err(|error| error.to_string())?;
        let parse = || {
            let key = key.strip_prefix("tween-preview:")?;
            let (key, field) = key.rsplit_once(':')?;
            let (revision, index) = key.rsplit_once(':')?;
            if revision != asset.revision || asset_id != asset.asset_id {
                return None;
            }
            Some((index.parse::<usize>().ok()?, field))
        };
        let (index, field) =
            parse().ok_or("The tween changed; use the refreshed preview controls")?;
        let (name, kind) = asset
            .targets
            .iter()
            .nth(index)
            .ok_or("Preview binding no longer exists")?;
        let mut binding = self.preview_binding(asset_id, name, *kind);
        match field {
            "node" => {
                binding.node_id = if value.is_empty() || value == "Unbound" {
                    String::new()
                } else {
                    self.workspace
                        .state
                        .expanded_nodes()
                        .iter()
                        .find(|node| {
                            node.id == value || format!("{} ({})", node.name, node.id) == value
                        })
                        .ok_or("Preview node no longer exists")?
                        .id
                        .clone()
                };
            }
            "target" => {
                if binding.target.label() != value {
                    binding.target = TweenPreviewTarget::choices(*kind)
                        .into_iter()
                        .find(|choice| choice.label() == value)
                        .ok_or("Target does not match the binding's value type")?;
                }
            }
            "component" | "field" => {
                let TweenPreviewTarget::Component {
                    component,
                    field: path,
                    ..
                } = &mut binding.target
                else {
                    return Err("Choose Component field first".into());
                };
                if field == "component" {
                    *component = value.into();
                } else {
                    *path = value.into();
                }
            }
            _ => return Err("Unknown preview binding field".into()),
        }
        self.tween_preview_bindings
            .entry(asset_id.into())
            .or_default()
            .insert(name.clone(), binding);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
