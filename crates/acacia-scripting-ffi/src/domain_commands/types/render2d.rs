use acacia_core::{AssetId, Entity};
use acacia_scripting_core::FfiLight2D;
use glam::Vec2;

#[derive(Debug)]
pub enum Render2dCommand {
    SetLight2D {
        entity: Entity,
        data: FfiLight2D,
    },
    SetShadowCaster2D {
        entity: Entity,
        shape: Vec<Vec2>,
    },
    SetSpriteRendererSprite {
        entity: Entity,
        sprite: AssetId,
    },
    SetSpriteRendererFlipX {
        entity: Entity,
        flip: bool,
    },
    SetSpriteRendererFlipY {
        entity: Entity,
        flip: bool,
    },
    SetSpriteRendererVisible {
        entity: Entity,
        visible: bool,
    },
    SetSpriteRendererSortingOrder {
        entity: Entity,
        order: i16,
    },
    SetTilemapTile {
        entity: Entity,
        x: u32,
        y: u32,
        tile: Option<u16>,
    },
    #[cfg(feature = "acacia-animation")]
    PlayAnimator2D {
        entity: Entity,
        animation: AssetId,
    },
    #[cfg(feature = "acacia-animation")]
    PauseAnimator2D {
        entity: Entity,
    },
    #[cfg(feature = "acacia-animation")]
    ResumeAnimator2D {
        entity: Entity,
    },
    #[cfg(feature = "acacia-animation")]
    SetAnimator2DSpeed {
        entity: Entity,
        speed: f32,
    },
}
