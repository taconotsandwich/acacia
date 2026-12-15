//! The scene preview's bindings: which node and property each target of
//! the selected tween drives. They live in the session, never in the clip.

use std::collections::BTreeMap;

use acacia_editor::session::{
    EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession, SessionDomain,
};
use acacia_editor::state::{InspectorField, TimelinePanelView};
use acacia_tween::TweenClip;
use acacia_value::ValueShape;

use crate::motion_paths::TweenMotionView;
use crate::project::{self, TweenPreviewAsset};
use crate::tween_preview::{TweenPreviewBinding, TweenPreviewTarget};

/// The preview bindings of each tween asset, by target name.
#[derive(Debug, Default)]
struct TweenPreviewBindings(BTreeMap<String, BTreeMap<String, TweenPreviewBinding>>);

impl SessionDomain for TweenPreviewBindings {}

/// Failure preparing a tween preview request from the editor session.
#[derive(Debug)]
pub enum TweenPreviewRequestError {
    PlayModeActive,
    Project(Box<acacia_editor::project::EditorProjectError>),
    StaleRevision,
    UnboundTarget { name: String },
}

impl std::fmt::Display for TweenPreviewRequestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::PlayModeActive => write!(f, "End play mode before previewing a tween"),
            Self::Project(source) => write!(f, "{source}"),
            Self::StaleRevision => write!(f, "The tween changed; use the refreshed preview controls"),
            Self::UnboundTarget { name } => write!(f, "Configure the preview binding '{name}' in Inspector"),
        }
    }
}

impl std::error::Error for TweenPreviewRequestError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Project(source) => Some(source.as_ref()),
            Self::PlayModeActive | Self::StaleRevision | Self::UnboundTarget { .. } => None,
        }
    }
}

/// The scene preview of the selected tween.
pub trait TweenPreviewing {
    /// The selected tween, while it is still at `revision`, and the binding
    /// of each of its targets. Fails in play mode or while a target is not
    /// bound.
    fn tween_preview_request(
        &self,
        revision: &str,
    ) -> Result<(TweenClip, Vec<TweenPreviewBinding>), TweenPreviewRequestError>;
}

impl TweenPreviewing for EditorSession {
    fn tween_preview_request(
        &self,
        revision: &str,
    ) -> Result<(TweenClip, Vec<TweenPreviewBinding>), TweenPreviewRequestError> {
        if self.play_session_state().is_active() {
            return Err(TweenPreviewRequestError::PlayModeActive);
        }
        let asset = project::selected_tween_preview_asset(self.editor_state())
            .map_err(|error| TweenPreviewRequestError::Project(Box::new(error)))?;
        if asset.revision != revision {
            return Err(TweenPreviewRequestError::StaleRevision);
        }
        let mut bindings = Vec::new();
        for (name, kind) in &asset.targets {
            let binding = preview_binding(self, &asset.asset_id, name, *kind);
            if !preview_binding_ready(self, &binding) {
                return Err(TweenPreviewRequestError::UnboundTarget { name: name.clone() });
            }
            bindings.push(binding);
        }
        Ok((asset.clip, bindings))
    }
}

/// The preview rows of the selected tween, with `view`'s playback gated on
/// every target being bound.
pub(super) fn read_tween_preview(session: &EditorSession, view: &mut TimelinePanelView) -> Vec<InspectorField> {
    let asset = match project::selected_tween_preview_asset(session.editor_state()) {
        Ok(asset) => asset,
        Err(error) => {
            view.status_label = error.to_string();
            return Vec::new();
        }
    };
    view.playback_enabled = !session.play_session_state().is_active()
        && asset.targets.iter().all(|(name, kind)| {
            preview_binding_ready(session, &preview_binding(session, &asset.asset_id, name, *kind))
        });
    if !view.playback_enabled {
        view.status_label = "Set preview bindings in Inspector; lanes use parent-local seconds".into();
    }
    preview_fields(session, &asset)
}

/// The selected tween as the viewport draws its motion paths, with each
/// target's binding as the session holds it.
pub(super) fn read_tween_motion(session: &EditorSession) -> Option<TweenMotionView> {
    let asset = project::selected_tween_preview_asset(session.editor_state()).ok()?;
    let bindings = asset
        .targets
        .iter()
        .map(|(name, kind)| preview_binding(session, &asset.asset_id, name, *kind))
        .collect();
    Some(TweenMotionView {
        clip: asset.clip.serialize().ok()?,
        asset_id: asset.asset_id,
        revision: asset.revision,
        bindings,
        keys: asset.keys,
    })
}

/// Set one preview row of the tween `asset_id`.
pub(super) fn set_tween_preview_field(
    session: &mut EditorSession,
    asset_id: &str,
    key: &str,
    value: &str,
) -> EditorCommandResult {
    let result = edit_preview_binding(session, asset_id, key, value);
    let hints = vec![EditorRefreshHint::Inspector, EditorRefreshHint::Assets];
    match result {
        Ok(()) => EditorCommandResult::succeeded("Updated tween preview binding.", "tween", hints),
        Err(error) => EditorCommandResult::failed(error, "tween", EditorCommandErrorKind::Validation, hints),
    }
}

fn preview_binding(session: &EditorSession, asset: &str, name: &str, kind: ValueShape) -> TweenPreviewBinding {
    session
        .domain::<TweenPreviewBindings>()
        .and_then(|bindings| bindings.0.get(asset))
        .and_then(|bindings| bindings.get(name))
        .filter(|binding| binding.target.kind() == kind)
        .cloned()
        .unwrap_or_else(|| TweenPreviewBinding {
            name: name.into(),
            node_id: String::new(),
            target: TweenPreviewTarget::choices(kind).remove(0),
        })
}

fn preview_binding_ready(session: &EditorSession, binding: &TweenPreviewBinding) -> bool {
    session
        .editor_state()
        .expanded_nodes()
        .iter()
        .any(|node| node.id == binding.node_id)
        && target_fields(&binding.target)
            .iter()
            .all(|(_, _, value)| !value.trim().is_empty())
}

fn preview_fields(session: &EditorSession, asset: &TweenPreviewAsset) -> Vec<InspectorField> {
    let mut fields = Vec::new();
    for (index, (name, kind)) in asset.targets.iter().enumerate() {
        let binding = preview_binding(session, &asset.asset_id, name, *kind);
        let key = format!("tween-preview:{}:{index}", asset.revision);
        let row = |label: &str, path: &str, value: &str, widget: &str| {
            InspectorField::new("Tween", format!("Preview {name}: {label}"), value)
                .editable_with_kind(&format!("{key}:{path}"), widget)
        };
        let mut node = row("Node", "node", &binding.node_id, "enum");
        node.value = session
            .editor_state()
            .expanded_nodes()
            .iter()
            .find(|node| node.id == binding.node_id)
            .map_or_else(|| "Unbound".into(), |node| format!("{} ({})", node.name, node.id));
        node.enum_variants.push("Unbound".into());
        for item in session.editor_state().expanded_nodes() {
            node.enum_variants.push(format!("{} ({})", item.name, item.id));
        }
        fields.push(node);
        let mut property = row("Target", "target", binding.target.label(), "enum");
        property.enum_variants = TweenPreviewTarget::choices(*kind)
            .iter()
            .map(|choice| choice.label().to_owned())
            .collect();
        fields.push(property);
        for (label, path, value) in target_fields(&binding.target) {
            fields.push(row(label, path, value, "text"));
        }
    }
    fields
}

fn edit_preview_binding(session: &mut EditorSession, asset_id: &str, key: &str, value: &str) -> Result<(), String> {
    if session.play_session_state().is_active() {
        return Err("End play mode before configuring tween preview".into());
    }
    let asset = project::selected_tween_preview_asset(session.editor_state()).map_err(|error| error.to_string())?;
    let parse = || {
        let key = key.strip_prefix("tween-preview:")?;
        let (key, field) = key.rsplit_once(':')?;
        let (revision, index) = key.rsplit_once(':')?;
        if revision != asset.revision || asset_id != asset.asset_id {
            return None;
        }
        Some((index.parse::<usize>().ok()?, field))
    };
    let (index, field) = parse().ok_or("The tween changed; use the refreshed preview controls")?;
    let (name, kind) = asset
        .targets
        .iter()
        .nth(index)
        .ok_or("Preview binding no longer exists")?;
    let mut binding = preview_binding(session, asset_id, name, *kind);
    match field {
        "node" => {
            binding.node_id = if value.is_empty() || value == "Unbound" {
                String::new()
            } else {
                session
                    .editor_state()
                    .expanded_nodes()
                    .iter()
                    .find(|node| node.id == value || format!("{} ({})", node.name, node.id) == value)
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
        _ => set_target_field(&mut binding.target, field, value)?,
    }
    session
        .domain_mut::<TweenPreviewBindings>()
        .0
        .entry(asset_id.into())
        .or_default()
        .insert(name.clone(), binding);
    Ok(())
}

/// The text rows of `target`: (label, field, value).
fn target_fields(target: &TweenPreviewTarget) -> Vec<(&'static str, &'static str, &str)> {
    match target {
        TweenPreviewTarget::Component { component, field, .. } => {
            vec![("Component", "component", component), ("Field", "field", field)]
        }
        TweenPreviewTarget::Material { parameter, .. } => {
            vec![("Parameter", "parameter", parameter)]
        }
        _ => Vec::new(),
    }
}

/// Set the text row `field` of `target`.
fn set_target_field(target: &mut TweenPreviewTarget, field: &str, value: &str) -> Result<(), String> {
    let text = match (target, field) {
        (TweenPreviewTarget::Component { component, .. }, "component") => component,
        (TweenPreviewTarget::Component { field, .. }, "field") => field,
        (TweenPreviewTarget::Material { parameter, .. }, "parameter") => parameter,
        _ => return Err("Field does not belong to the selected preview target".into()),
    };
    *text = value.into();
    Ok(())
}

#[cfg(test)]
#[path = "../tests/session/preview.rs"]
mod tests;
