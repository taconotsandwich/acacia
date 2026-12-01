//! Live UI runtime inspection provider (`"acacia.ui"` domain).

use std::collections::HashMap;

use acacia_app::App;
use acacia_core::{AssetId, Entity};
use acacia_ecs::{Phase, Resource, World};
use acacia_inspection::{
    InspectionIdentity, InspectionProvider, InspectionProviderFactory, InspectionRecord, LINKED_INSPECTION_PROVIDERS,
};
use acacia_loader::AssetServer;
use acacia_ui_input::UiPointerCapture;
use acacia_ui_mount::{UICanvas, UiDocumentStore};
use uuid::Uuid;

pub use acacia_ui_mount::inspection::{
    UI_INSPECTION_CANVAS_PAYLOAD, UI_INSPECTION_DOMAIN, UI_INSPECTION_QUERY_PAYLOAD, UiCanvasInspection,
    UiCanvasRenderMode, UiCanvasScaleMode, UiCanvasSnapshotContext, UiComputedStyleEntry, UiElementIdSnapshot,
    UiElementInspection, UiElementStyleDetail, UiInspectionQuery, UiStyleInspectionMode, decode_ui_canvas,
    decode_ui_query, encode_ui_canvas, encode_ui_query, snapshot_mounted_canvas,
};

/// Installed by [`UiInspectionProvider::prepare`] to mark a running world as
/// UI-inspectable and track transient frame interaction state such as pointer
/// capture.
#[derive(Default)]
struct UiInspectionRecorder {
    frame: u64,
    pressed_by_canvas: HashMap<Entity, u32>,
}

impl Resource for UiInspectionRecorder {}

/// Runtime [`InspectionProvider`] for the `"acacia.ui"` domain.
pub struct UiInspectionProvider;

/// Constructs a boxed [`UiInspectionProvider`] for inspection registration.
pub fn ui_inspection_provider() -> Box<dyn InspectionProvider> {
    Box::new(UiInspectionProvider)
}

#[acacia_inspection::linkme::distributed_slice(LINKED_INSPECTION_PROVIDERS)]
#[linkme(crate = acacia_inspection::linkme)]
pub(crate) static LINKED_UI_INSPECTION: InspectionProviderFactory = InspectionProviderFactory(ui_inspection_provider);

fn record_ui_inspection_system(world: &mut World) {
    let mut pressed = HashMap::new();
    if let (Some(store), Some(capture)) = (
        world.get_resource::<UiDocumentStore>(),
        world.get_resource::<UiPointerCapture>(),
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
    if let Some(recorder) = world.get_resource_mut::<UiInspectionRecorder>() {
        recorder.frame = recorder.frame.saturating_add(1);
        recorder.pressed_by_canvas = pressed;
    }
}

impl InspectionProvider for UiInspectionProvider {
    fn domain(&self) -> &str {
        UI_INSPECTION_DOMAIN
    }

    fn prepare(&self, app: &mut App) {
        if app.world.get_resource::<UiInspectionRecorder>().is_none() {
            app.add_resource(UiInspectionRecorder::default());
        }
        app.add_exclusive_system(Phase::LateUpdate, record_ui_inspection_system);
    }

    fn capture(&self, world: &World, query: &[u8]) -> Result<Vec<InspectionRecord>, String> {
        let Some(recorder) = world.get_resource::<UiInspectionRecorder>() else {
            return Ok(Vec::new());
        };
        let Some(store) = world.get_resource::<UiDocumentStore>() else {
            return Ok(Vec::new());
        };
        let query = decode_ui_query(query)?;
        let server = world.get_resource::<AssetServer>();

        let mut canvases: Vec<(u8, i16, Uuid, Entity, &acacia_ui_mount::MountedUiInstance)> = store
            .iter()
            .filter_map(|(&entity, instance)| {
                let uuid = entity_uuid(world, entity);
                if query.canvas_entity.is_some_and(|filter| filter != uuid) {
                    return None;
                }
                let (sort_layer, sort_order) = world
                    .get_component::<UICanvas>(entity)
                    .map_or((1, 0), |c| (c.sort_layer, c.sort_order));
                Some((sort_layer, sort_order, uuid, entity, instance))
            })
            .collect();
        canvases.sort_by_key(|(sort_layer, sort_order, uuid, _, _)| (*sort_layer, *sort_order, *uuid));

        let mut records = Vec::with_capacity(canvases.len());
        for (sort_layer, sort_order, uuid, entity, instance) in canvases {
            let document_asset_id = world
                .get_component::<UICanvas>(entity)
                .map(|canvas| canvas.document.id())
                .filter(|id| *id != AssetId::NIL);
            let document_path =
                document_asset_id.and_then(|id| server.as_deref().and_then(|asset_server| asset_server.id_to_path(id)));
            let context = UiCanvasSnapshotContext {
                sort_layer,
                sort_order,
                document_asset: document_asset_id.map(|id| id.uuid()),
                document_path,
                pressed_node: recorder.pressed_by_canvas.get(&entity).copied(),
            };
            let snapshot = snapshot_mounted_canvas(uuid, instance, &context, &query);
            let payload = encode_ui_canvas(&snapshot)?;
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
