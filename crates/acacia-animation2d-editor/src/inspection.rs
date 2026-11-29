use acacia_animation2d::inspection::{
    SpriteAnimationInspectionRecorder, install_sprite_animation_inspection,
};
use acacia_app::App;
use acacia_binary::typed_payload;
use acacia_core::playback::{PLAYBACK_ROWS_PAYLOAD, SPRITE_PLAYBACK_INSPECTION_DOMAIN};
use acacia_ecs::World;
use acacia_editor_play::InspectionRecord;
use acacia_editor_runtime::inspection::{InspectionProvider, history_record, identity};

const LINKED_SPRITES: fn() -> Box<dyn InspectionProvider> = || Box::new(SpriteInspectionProvider);

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(acacia_editor_runtime::InspectionProviderFactory(
        LINKED_SPRITES,
    ));
}

struct SpriteInspectionProvider;

impl InspectionProvider for SpriteInspectionProvider {
    fn domain(&self) -> &str {
        SPRITE_PLAYBACK_INSPECTION_DOMAIN
    }

    fn prepare(&self, app: &mut App) {
        install_sprite_animation_inspection(app);
    }

    fn capture(&self, world: &World, _query: &[u8]) -> Result<Vec<InspectionRecord>, String> {
        let Some(recorder) = world.get_resource::<SpriteAnimationInspectionRecorder>() else {
            return Ok(Vec::new());
        };
        let mut records: Vec<InspectionRecord> = recorder
            .animators()
            .map(|(entity, rows)| {
                Ok(InspectionRecord {
                    identity: identity(entity, None),
                    payload: typed_payload::encode(PLAYBACK_ROWS_PAYLOAD, &rows)
                        .map_err(|error| error.to_string())?,
                })
            })
            .collect::<Result<_, String>>()?;
        records.push(history_record(recorder.history())?);
        Ok(records)
    }
}
