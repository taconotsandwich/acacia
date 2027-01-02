//! Live UI runtime inspection provider (`"acacia.ui"` domain).

use acacia_core::engine::EntityBits;
use std::collections::HashMap;

use acacia_app::{App, SortLayer, SortOrder};
use acacia_core::{AssetId, Entity};
use acacia_ecs::{Phase, Resource, World};
use acacia_inspection::{InspectionIdentity, InspectionProvider, InspectionRecord};
use acacia_loader::AssetServer;
use acacia_ui_input::UIPointerCapture;
use acacia_ui_mount::{UICanvas, UIDocumentStore};
use uuid::Uuid;

pub use acacia_ui_mount::inspection::{
    UI_INSPECTION_CANVAS_PAYLOAD, UI_INSPECTION_DOMAIN, UI_INSPECTION_QUERY_PAYLOAD, UICanvasInspection,
    UICanvasRenderMode, UICanvasScaleMode, UICanvasSnapshotContext, UIComputedStyleEntry, UIElementIdSnapshot,
    UIElementInspection, UIElementStyleDetail, UIInspectionQuery, UIStyleInspectionMode, decode_ui_canvas,
    decode_ui_query, encode_ui_canvas, encode_ui_query, snapshot_mounted_canvas,
};

/// Installed by [`UIInspectionProvider::prepare`] to mark a running world as
/// UI-inspectable and track transient frame interaction state such as pointer
/// capture.
#[derive(Default)]
struct UIInspectionRecorder {
    frame: u64,
    pressed_by_canvas: HashMap<Entity, Entity>,
}

impl Resource for UIInspectionRecorder {}

/// Runtime [`InspectionProvider`] for the `"acacia.ui"` domain.
pub struct UIInspectionProvider;

/// Constructs a boxed [`UIInspectionProvider`] for inspection registration.
pub fn ui_inspection_provider() -> Box<dyn InspectionProvider> {
    Box::new(UIInspectionProvider)
}

fn record_ui_inspection_system(world: &mut World) {
    let mut pressed = HashMap::new();
    if let (Some(store), Some(capture)) = (
        world.get_resource::<UIDocumentStore>(),
        world.get_resource::<UIPointerCapture>(),
    ) {
        for (&entity, instance) in store.iter() {
            if let Some((_, _, node)) = capture
                .bound_on(instance.target_window)
                .find(|(_, canvas, _)| *canvas == entity)
            {
                pressed.insert(entity, node);
            }
        }
    }
    if let Some(mut recorder) = world.get_resource_mut::<UIInspectionRecorder>() {
        recorder.frame = recorder.frame.saturating_add(1);
        recorder.pressed_by_canvas = pressed;
    }
}

impl InspectionProvider for UIInspectionProvider {
    fn domain(&self) -> &str {
        UI_INSPECTION_DOMAIN
    }

    fn prepare(&self, app: &mut App) {
        if app.world.get_resource::<UIInspectionRecorder>().is_none() {
            app.add_resource(UIInspectionRecorder::default());
        }
        app.add_exclusive_system(Phase::LateUpdate, record_ui_inspection_system);
    }

    fn capture(
        &self,
        world: &World,
        query: &[u8],
    ) -> Result<Vec<InspectionRecord>, acacia_inspection::InspectionProviderError> {
        use acacia_inspection::InspectionProviderError;
        let Some(recorder) = world.get_resource::<UIInspectionRecorder>() else {
            return Ok(Vec::new());
        };
        let Some(store) = world.get_resource::<UIDocumentStore>() else {
            return Ok(Vec::new());
        };
        let query = decode_ui_query(query).map_err(|error| InspectionProviderError::InvalidQuery(Box::new(error)))?;
        let server = world.get_resource::<AssetServer>();

        let mut canvases: Vec<(SortLayer, SortOrder, Uuid, Entity, &acacia_ui_mount::MountedUIInstance)> = store
            .iter()
            .filter_map(|(&entity, instance)| {
                let uuid = entity_uuid(world, entity);
                if query.canvas_entity.is_some_and(|filter| filter != uuid) {
                    return None;
                }
                let (sort_layer, sort_order) = world
                    .get_component::<UICanvas>(entity)
                    .map_or((SortLayer::new(1), SortOrder::new(0)), |c| {
                        (c.sort_layer(), c.sort_order())
                    });
                Some((sort_layer, sort_order, uuid, entity, instance))
            })
            .collect();
        canvases.sort_by_key(|(sort_layer, sort_order, uuid, _, _)| (*sort_layer, *sort_order, *uuid));

        let mut records = Vec::with_capacity(canvases.len());
        for (sort_layer, sort_order, uuid, entity, instance) in canvases {
            let document_asset_id = world
                .get_component::<UICanvas>(entity)
                .map(|canvas| canvas.document_id().id())
                .filter(|id| *id != AssetId::NIL);
            let document_path =
                document_asset_id.and_then(|id| server.as_deref().and_then(|asset_server| asset_server.id_to_path(id)));
            let context = UICanvasSnapshotContext {
                sort_layer,
                sort_order,
                document_asset: document_asset_id.map(|id| id.value()),
                document_path,
                pressed_node: recorder.pressed_by_canvas.get(&entity).copied(),
            };
            let snapshot = snapshot_mounted_canvas(world, uuid, instance, &context, &query);
            let payload =
                encode_ui_canvas(&snapshot).map_err(|error| InspectionProviderError::Domain(Box::new(error)))?;
            records.push(InspectionRecord {
                identity: InspectionIdentity {
                    entity: uuid,
                    graph_revision: None,
                    execution: None,
                    source_node: None,
                },
                payload,
            });
        }
        Ok(records)
    }
}

fn entity_uuid(world: &World, entity: Entity) -> Uuid {
    world
        .get_entity_id(entity)
        .unwrap_or_else(|| Uuid::from_u64_pair(u64::from(entity.index()), u64::from(entity.generation())))
}

#[cfg(test)]
#[path = "tests/inspection.rs"]
mod tests;
