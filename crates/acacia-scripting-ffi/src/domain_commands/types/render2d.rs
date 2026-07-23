use acacia_core::{AssetId, Entity};
use acacia_scripting_core::FfiLight2D;
#[cfg(feature = "acacia-tilemap")]
use acacia_tilemap::TileCell;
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
    #[cfg(feature = "acacia-tilemap")]
    SetTilemapTile {
        entity: Entity,
        x: u32,
        y: u32,
        tile: TileCell,
    },
}
