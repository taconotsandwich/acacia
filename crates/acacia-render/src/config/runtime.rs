//! Runtime renderer addressing and feature overrides layered above
//! [`assemble_renderers`](super::assemble_renderers).
//!
//! Every runtime call addresses a renderer by `(CameraSourceKind, Option<AssetId>)`,
//! where `None` or `Some(AssetId::NIL)` selects the kind's default renderer.
//! Successful edits are recorded on [`CameraRenderers`] and replayed after every
//! subsequent assembly so quality-level switches and reloads preserve them.

use std::sync::Arc;

use acacia_binary::{Table, Value};
use acacia_core::{AssetId, SettingSchema};
use acacia_ecs::World;

use crate::feature::AcaciaRenderFeatureInfo;
use crate::pipeline::{FeatureEntry, RendererOverride, RendererOverrideEntry};
use crate::{AcaciaRenderer, CameraRenderers, CameraSourceKind, RenderPassEvent};

use super::{RenderConfigError, RenderFeatureConstructorRegistry};

/// Where an addressed renderer currently lives in the `World`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RendererSlot {
    Named(AssetId),
    Kind(CameraSourceKind),
    Live,
}

fn normalize_renderer_id(renderer: Option<AssetId>) -> Option<AssetId> {
    renderer.filter(|id| *id != AssetId::NIL)
}

fn resolve_slot(world: &World, kind: CameraSourceKind, renderer: Option<AssetId>) -> Option<RendererSlot> {
    let renderer = normalize_renderer_id(renderer);
    let has_live = world.get_resource::<AcaciaRenderer>().is_some();
    if let Some(renderers) = world.get_resource::<CameraRenderers>() {
        if let Some(id) = renderer {
            let id = renderers.substitute(id);
            if renderers.renderer_kind(id).is_some_and(|actual| actual != kind) {
                return None;
            }
            if renderers.renderer(id).is_some() {
                return Some(RendererSlot::Named(id));
            }
            if renderers.default_renderer(kind) == Some(id) {
                if renderers.kind_renderer(kind).is_some() {
                    return Some(RendererSlot::Kind(kind));
                }
                if has_live && (renderers.live_kind() == Some(kind) || renderers.live_kind().is_none()) {
                    return Some(RendererSlot::Live);
                }
            }
            return None;
        }
        if renderers.kind_renderer(kind).is_some() {
            return Some(RendererSlot::Kind(kind));
        }
        if has_live
            && (renderers.live_kind() == Some(kind) || renderers.live_kind().is_none() || !renderers.is_assembled())
        {
            return Some(RendererSlot::Live);
        }
        return None;
    }
    if renderer.is_none() && has_live {
        Some(RendererSlot::Live)
    } else {
        None
    }
}

fn with_slot<R>(world: &World, slot: RendererSlot, f: impl FnOnce(&AcaciaRenderer) -> R) -> Option<R> {
    match slot {
        RendererSlot::Named(id) => world
            .get_resource::<CameraRenderers>()
            .and_then(|renderers| renderers.renderer(id).map(f)),
        RendererSlot::Kind(kind) => world
            .get_resource::<CameraRenderers>()
            .and_then(|renderers| renderers.kind_renderer(kind).map(f)),
        RendererSlot::Live => world.get_resource::<AcaciaRenderer>().map(|live| f(&live)),
    }
}

fn with_slot_mut<R>(world: &mut World, slot: RendererSlot, f: impl FnOnce(&mut AcaciaRenderer) -> R) -> Option<R> {
    match slot {
        RendererSlot::Named(id) => world
            .get_resource_mut::<CameraRenderers>()
            .as_deref_mut()
            .and_then(|renderers| renderers.renderer_mut(id))
            .map(f),
        RendererSlot::Kind(kind) => world
            .get_resource_mut::<CameraRenderers>()
            .as_deref_mut()
            .and_then(|renderers| renderers.kind_renderer_mut(kind))
            .map(f),
        RendererSlot::Live => world.get_resource_mut::<AcaciaRenderer>().map(|mut live| f(&mut live)),
    }
}

fn not_found(kind: CameraSourceKind, renderer: Option<AssetId>) -> RenderConfigError {
    RenderConfigError::RendererNotFound {
        kind,
        renderer: normalize_renderer_id(renderer),
    }
}

/// The number of features in the addressed renderer, or `0` if none exists.
pub fn renderer_feature_count(world: &World, kind: CameraSourceKind, renderer: Option<AssetId>) -> usize {
    let Some(slot) = resolve_slot(world, kind, renderer) else {
        return 0;
    };
    with_slot(world, slot, AcaciaRenderer::feature_count).unwrap_or(0)
}

/// Metadata for every feature in the addressed renderer, in draw order.
pub fn renderer_feature_info(
    world: &World,
    kind: CameraSourceKind,
    renderer: Option<AssetId>,
) -> Option<Vec<AcaciaRenderFeatureInfo>> {
    let slot = resolve_slot(world, kind, renderer)?;
    with_slot(world, slot, AcaciaRenderer::feature_info)
}

/// The native [`SettingSchema`] of a feature in the addressed renderer, or of
/// `kind`'s renderer settings when `feature_id` is `None` or empty.
pub fn renderer_setting_schema(
    world: &World,
    kind: CameraSourceKind,
    renderer: Option<AssetId>,
    feature_id: Option<&str>,
) -> Result<Arc<SettingSchema>, RenderConfigError> {
    let feature_id = feature_id.filter(|id| !id.is_empty());
    match feature_id {
        None => world
            .get_resource::<RenderFeatureConstructorRegistry>()
            .and_then(|registry| registry.renderer_settings(kind).cloned())
            .ok_or_else(|| not_found(kind, renderer)),
        Some(id) => {
            if let Some(schema) = world
                .get_resource::<RenderFeatureConstructorRegistry>()
                .and_then(|registry| {
                    registry
                        .descriptor(id)
                        .map(|descriptor| Arc::clone(descriptor.settings_schema()))
                })
            {
                return Ok(schema);
            }
            let slot = resolve_slot(world, kind, renderer).ok_or_else(|| not_found(kind, renderer))?;
            with_slot(world, slot, |pipeline| {
                pipeline
                    .entry(id)
                    .map(|entry| Arc::new(entry.feature.settings_schema()))
            })
            .flatten()
            .ok_or_else(|| RenderConfigError::FeatureNotFound { id: id.to_owned() })
        }
    }
}

/// Toggle a feature on or off in the addressed renderer and record the override.
pub fn set_renderer_feature_enabled(
    world: &mut World,
    kind: CameraSourceKind,
    renderer: Option<AssetId>,
    id: &str,
    enabled: bool,
) -> Result<(), RenderConfigError> {
    let entry = RendererOverrideEntry {
        kind,
        renderer: normalize_renderer_id(renderer),
        op: RendererOverride::SetFeatureEnabled {
            id: id.to_owned(),
            enabled,
        },
    };
    apply_and_record(world, entry)
}

/// Update one setting of a feature in the addressed renderer, validating and
/// reconstructing through [`RenderFeatureConstructorRegistry`] before mutating,
/// and record the override.
pub fn set_renderer_feature_setting(
    world: &mut World,
    kind: CameraSourceKind,
    renderer: Option<AssetId>,
    id: &str,
    key: &str,
    value: Value,
) -> Result<(), RenderConfigError> {
    let entry = RendererOverrideEntry {
        kind,
        renderer: normalize_renderer_id(renderer),
        op: RendererOverride::SetFeatureSetting {
            id: id.to_owned(),
            key: key.to_owned(),
            value,
        },
    };
    apply_and_record(world, entry)
}

/// Construct and insert a registered feature into the addressed renderer and
/// record the override.
#[expect(clippy::too_many_arguments, reason = "matches the C ABI parameters")]
pub fn insert_renderer_feature(
    world: &mut World,
    kind: CameraSourceKind,
    renderer: Option<AssetId>,
    id: &str,
    enabled: bool,
    event: Option<RenderPassEvent>,
    order: Option<i32>,
    settings: &Table,
) -> Result<(), RenderConfigError> {
    let entry = RendererOverrideEntry {
        kind,
        renderer: normalize_renderer_id(renderer),
        op: RendererOverride::InsertFeature {
            id: id.to_owned(),
            enabled,
            event,
            order,
            settings: settings.clone(),
        },
    };
    apply_and_record(world, entry)
}

/// Remove a feature from the addressed renderer (validating remaining slots)
/// and record the override.
pub fn remove_renderer_feature(
    world: &mut World,
    kind: CameraSourceKind,
    renderer: Option<AssetId>,
    id: &str,
) -> Result<(), RenderConfigError> {
    let entry = RendererOverrideEntry {
        kind,
        renderer: normalize_renderer_id(renderer),
        op: RendererOverride::RemoveFeature { id: id.to_owned() },
    };
    apply_and_record(world, entry)
}

/// Reposition a feature in the addressed renderer by `(event, order)` and
/// record the override.
pub fn move_renderer_feature(
    world: &mut World,
    kind: CameraSourceKind,
    renderer: Option<AssetId>,
    id: &str,
    event: Option<RenderPassEvent>,
    order: i32,
) -> Result<(), RenderConfigError> {
    let entry = RendererOverrideEntry {
        kind,
        renderer: normalize_renderer_id(renderer),
        op: RendererOverride::MoveFeature {
            id: id.to_owned(),
            event,
            order,
        },
    };
    apply_and_record(world, entry)
}

fn apply_and_record(world: &mut World, entry: RendererOverrideEntry) -> Result<(), RenderConfigError> {
    apply_override(world, &entry)?;
    if let Some(mut renderers) = world.get_resource_mut::<CameraRenderers>() {
        renderers.record_override(entry);
    }
    Ok(())
}

/// Replay all recorded post-assembly edits and runtime feature overrides after
/// [`assemble_renderers`](super::assemble_renderers) writes the assembled renderers.
pub(super) fn replay_after_assembly(world: &mut World) {
    let Some((edits, overrides)) = world
        .get_resource::<CameraRenderers>()
        .map(|renderers| (renderers.post_assembly_edits(), renderers.overrides()))
    else {
        return;
    };
    for (kind, apply) in edits {
        if let Some(slot) = resolve_slot(world, kind, None) {
            let _ = with_slot_mut(world, slot, |pipeline| apply(pipeline));
        }
    }
    for entry in overrides {
        if let Err(error) = apply_override(world, &entry) {
            tracing::warn!("replaying renderer override failed: {error}");
        }
    }
    crate::script_feature::replay_script_features(world);
}

fn apply_override(world: &mut World, entry: &RendererOverrideEntry) -> Result<(), RenderConfigError> {
    let slot = resolve_slot(world, entry.kind, entry.renderer).ok_or_else(|| not_found(entry.kind, entry.renderer))?;
    match &entry.op {
        RendererOverride::SetFeatureEnabled { id, enabled } => {
            let found = with_slot_mut(world, slot, |pipeline| pipeline.set_feature_enabled(id, *enabled))
                .ok_or_else(|| not_found(entry.kind, entry.renderer))?;
            if found {
                Ok(())
            } else {
                Err(RenderConfigError::FeatureNotFound { id: id.clone() })
            }
        }
        RendererOverride::SetFeatureSetting { id, key, value } => {
            let existing = with_slot(world, slot, |pipeline| {
                pipeline
                    .entry(id)
                    .map(|existing| (existing.settings.clone(), existing.event, existing.order))
            })
            .ok_or_else(|| not_found(entry.kind, entry.renderer))?
            .ok_or_else(|| RenderConfigError::FeatureNotFound { id: id.clone() })?;
            let (mut settings, event, order) = existing;
            settings.insert(key.clone(), value.clone());
            let constructed = {
                let registry = world
                    .get_resource::<RenderFeatureConstructorRegistry>()
                    .ok_or(RenderConfigError::MissingConstructorRegistry)?;
                if !registry.contains(id) {
                    return Err(RenderConfigError::UnknownFeatureId { id: id.clone() });
                }
                registry.construct(id, &settings, entry.kind)?
            };
            with_slot_mut(world, slot, |pipeline| {
                let enabled = pipeline.entry(id).is_some_and(FeatureEntry::enabled);
                let mut replacement = FeatureEntry::new(constructed, enabled);
                replacement.event = event;
                replacement.order = order;
                replacement.settings = settings;
                pipeline.replace_entry(replacement);
            })
            .ok_or_else(|| not_found(entry.kind, entry.renderer))
        }
        RendererOverride::InsertFeature {
            id,
            enabled,
            event,
            order,
            settings,
        } => {
            let duplicate_id = with_slot(world, slot, |pipeline| pipeline.entry(id).map(FeatureEntry::id))
                .ok_or_else(|| not_found(entry.kind, entry.renderer))?;
            if let Some(feature_id) = duplicate_id {
                return Err(RenderConfigError::PipelineValidationFailed {
                    errors: vec![crate::pipeline::PipelineValidationError::DuplicateFeatureId { feature_id }],
                });
            }
            let constructed = {
                let registry = world
                    .get_resource::<RenderFeatureConstructorRegistry>()
                    .ok_or(RenderConfigError::MissingConstructorRegistry)?;
                if !registry.contains(id) {
                    return Err(RenderConfigError::UnknownFeatureId { id: id.clone() });
                }
                registry.construct(id, settings, entry.kind)?
            };
            let mut new_entry = FeatureEntry::new(constructed, *enabled);
            let resolved_event = event.or(new_entry.event);
            if resolved_event.is_none() {
                return Err(RenderConfigError::MissingFeatureEvent { id: id.clone() });
            }
            new_entry.event = resolved_event;
            new_entry.order = order.unwrap_or(new_entry.order);
            new_entry.settings = settings.clone();
            let inserted_id = new_entry.id();
            with_slot_mut(world, slot, |pipeline| {
                pipeline.place(new_entry);
                if let Err(errors) = pipeline.validate() {
                    let _ = pipeline.take(inserted_id);
                    return Err(RenderConfigError::PipelineValidationFailed { errors });
                }
                Ok(())
            })
            .ok_or_else(|| not_found(entry.kind, entry.renderer))?
        }
        RendererOverride::RemoveFeature { id } => with_slot_mut(world, slot, |pipeline| {
            let Some(index) = pipeline.feature_index(id) else {
                return Err(RenderConfigError::FeatureNotFound { id: id.clone() });
            };
            let removed = pipeline.take(id).expect("indexed feature must exist");
            if let Err(errors) = pipeline.validate() {
                pipeline.insert_at(index, removed);
                return Err(RenderConfigError::PipelineValidationFailed { errors });
            }
            Ok(())
        })
        .ok_or_else(|| not_found(entry.kind, entry.renderer))?,
        RendererOverride::MoveFeature { id, event, order } => with_slot_mut(world, slot, |pipeline| {
            let Some(index) = pipeline.feature_index(id) else {
                return Err(RenderConfigError::FeatureNotFound { id: id.clone() });
            };
            let existing = pipeline.entry(id).expect("indexed feature must exist");
            let next_event = event.or(existing.event);
            if next_event.is_none() {
                return Err(RenderConfigError::MissingFeatureEvent { id: id.clone() });
            }
            let previous = pipeline.take(id).expect("indexed feature must exist");
            let mut moved = previous.clone();
            moved.event = next_event;
            moved.order = *order;
            pipeline.place(moved);
            if let Err(errors) = pipeline.validate() {
                let _ = pipeline.take(id);
                pipeline.insert_at(index, previous);
                return Err(RenderConfigError::PipelineValidationFailed { errors });
            }
            Ok(())
        })
        .ok_or_else(|| not_found(entry.kind, entry.renderer))?,
    }
}

#[cfg(test)]
#[path = "../tests/config/runtime.rs"]
mod tests;
