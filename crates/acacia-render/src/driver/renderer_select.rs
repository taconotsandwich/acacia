use acacia_core::{AssetId, Entity};
use acacia_ecs::World;

use crate::camera_source::CameraSourceKind;
use crate::pipeline::{AcaciaRenderer, BadRendererReason, CameraRenderers};

/// Log once per `(camera, renderer, reason)` when an assembled camera names
/// a renderer that is unknown, belongs to another camera kind, or is absent
/// in the active quality level.
pub(super) fn report_camera_renderer(
    world: &mut World,
    camera: Option<Entity>,
    requested: Option<AssetId>,
    kind: Option<CameraSourceKind>,
) {
    let Some((id, reason)) = world
        .get_resource_mut::<CameraRenderers>()
        .and_then(|mut renderers| renderers.check_and_record_bad_renderer(camera, requested, kind))
    else {
        return;
    };
    let camera_label = match camera {
        Some(entity) => format!("{entity:?}"),
        None => "default".to_string(),
    };
    match reason {
        BadRendererReason::WrongKind { expected, actual } => {
            tracing::error!(
                camera = ?camera,
                renderer = %id,
                expected = ?expected,
                actual = ?actual,
                "camera {camera_label} requested renderer {id} which is for {actual:?}, \
                 not {expected:?}; falling back to default {expected:?} renderer"
            );
        }
        BadRendererReason::AbsentInQualityLevel { level } => {
            tracing::error!(
                camera = ?camera,
                renderer = %id,
                quality_level = level,
                "camera {camera_label} requested renderer {id} which is absent in active \
                 quality level {level}; falling back to default renderer"
            );
        }
        BadRendererReason::Unknown => {
            tracing::error!(
                camera = ?camera,
                renderer = %id,
                "camera {camera_label} requested unknown renderer {id}; \
                 falling back to default renderer"
            );
        }
    }
}

/// The resolved renderer asset id an output draws with (`Assigned` or
/// `ProjectDefault`), or `None` when drawing through the built-in pipeline.
pub(crate) fn resolved_renderer_id(
    world: &World,
    renderer: Option<AssetId>,
    kind: Option<CameraSourceKind>,
) -> Option<AssetId> {
    let renderers = world.get_resource::<CameraRenderers>()?;
    match renderers.resolve(renderer, kind) {
        acacia_core::AssetReferenceResolution::Assigned(id)
        | acacia_core::AssetReferenceResolution::ProjectDefault(id) => Some(id),
        acacia_core::AssetReferenceResolution::BuiltIn => None,
    }
}

/// The baked renderer id an output draws with, or `None` when drawing through
/// the kind or live fallback renderer.
pub(super) fn selected_renderer(
    world: &World,
    renderer: Option<AssetId>,
    kind: Option<CameraSourceKind>,
) -> Option<AssetId> {
    let selected = resolved_renderer_id(world, renderer, kind)?;
    world
        .get_resource::<CameraRenderers>()?
        .renderer(selected)
        .map(|_| selected)
}

/// Run `f` with the pipeline an output of `renderer` and `kind` draws with:
/// the renderer's in [`CameraRenderers`], else the kind's there, else the live
/// [`AcaciaRenderer`].
pub(super) fn with_output_pipeline<R>(
    world: &World,
    renderer: Option<AssetId>,
    kind: Option<CameraSourceKind>,
    f: impl FnOnce(&AcaciaRenderer) -> R,
) -> R {
    let renderers = world.get_resource::<CameraRenderers>();
    let pipeline = renderers.as_deref().and_then(|renderers| {
        let selected = selected_renderer(world, renderer, kind);
        selected
            .and_then(|renderer| renderers.renderer(renderer))
            .or_else(|| kind.and_then(|kind| renderers.kind_renderer(kind)))
    });
    match pipeline {
        Some(pipeline) => f(pipeline),
        None => f(&world.resource::<AcaciaRenderer>()),
    }
}
