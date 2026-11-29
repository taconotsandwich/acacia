use acacia_animation3d::inspection::{
    ANIMATION3D_INSPECTION_DOMAIN, ANIMATOR_INSPECTION_PAYLOAD, AnimationInspectionRecorder,
    install_animation_inspection,
};
use acacia_app::App;
use acacia_binary::typed_payload;
use acacia_ecs::World;
use acacia_editor_play::GraphRevision;
use acacia_editor_play::InspectionRecord;
use acacia_editor_runtime::inspection::{InspectionProvider, history_record, identity};

const LINKED_ANIMATORS: fn() -> Box<dyn InspectionProvider> =
    || Box::new(AnimatorInspectionProvider);

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(acacia_editor_runtime::InspectionProviderFactory(
        LINKED_ANIMATORS,
    ));
}

struct AnimatorInspectionProvider;

impl InspectionProvider for AnimatorInspectionProvider {
    fn domain(&self) -> &str {
        ANIMATION3D_INSPECTION_DOMAIN
    }

    fn prepare(&self, app: &mut App) {
        install_animation_inspection(app);
    }

    fn capture(&self, world: &World, _query: &[u8]) -> Result<Vec<InspectionRecord>, String> {
        let Some(recorder) = world.get_resource::<AnimationInspectionRecorder>() else {
            return Ok(Vec::new());
        };
        let mut records: Vec<InspectionRecord> = recorder
            .animators()
            .map(|(entity, inspection)| {
                let revision = inspection.graph_revision.map(|revision| GraphRevision {
                    graph: inspection.graph.uuid(),
                    revision,
                });
                Ok(InspectionRecord {
                    identity: identity(entity, revision),
                    payload: typed_payload::encode(ANIMATOR_INSPECTION_PAYLOAD, inspection)
                        .map_err(|error| error.to_string())?,
                })
            })
            .collect::<Result<_, String>>()?;
        records.push(history_record(recorder.history())?);
        Ok(records)
    }
}
