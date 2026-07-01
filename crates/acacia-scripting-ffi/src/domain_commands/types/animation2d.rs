use acacia_core::{AssetId, Entity};

#[derive(Debug)]
pub enum Animation2dCommand {
    Play { entity: Entity, animation: AssetId },
    Pause { entity: Entity },
    Resume { entity: Entity },
    SetSpeed { entity: Entity, speed: f32 },
}
