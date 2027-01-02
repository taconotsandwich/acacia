use super::*;
use acacia_core::engine::EntityBits;
use acacia_ecs::world::World;

#[test]
fn frame_prep_no_op_without_gpu() {
    let mut world = World::new();
    prepare_sprite_frame_system(&mut world);
    assert!(world.get_resource::<SpriteInstanceBuffer>().is_none());
    assert!(world.get_resource::<SpritePreparedFrame>().is_none());
}

#[test]
fn next_capacity_starts_at_64() {
    assert_eq!(SpriteInstanceBuffer::next_capacity(0, 1), 64);
    assert_eq!(SpriteInstanceBuffer::next_capacity(0, 64), 64);
}

#[test]
fn next_capacity_doubles_on_demand() {
    assert_eq!(SpriteInstanceBuffer::next_capacity(0, 65), 128);
    assert_eq!(SpriteInstanceBuffer::next_capacity(128, 129), 256);
    assert_eq!(SpriteInstanceBuffer::next_capacity(256, 1000), 1024);
}

#[test]
fn next_capacity_no_op_when_already_sufficient() {
    assert_eq!(SpriteInstanceBuffer::next_capacity(256, 100), 256);
}

#[test]
fn build_prepared_atlases_dedups_and_preserves_order() {
    use crate::instance::SpriteInstance;
    let atlas_a = AssetId::new();
    let atlas_b = AssetId::new();
    let mk = |asset_id, texture| CollectedSprite {
        entity: acacia_core::Entity::new(0, 0),
        sort_key: 0,
        instance: SpriteInstance {
            affine2_row0: [0.0; 3],
            affine2_row1: [0.0; 3],
            region_uv: [0; 4],
            pivot: [0; 2],
            color: [0; 4],
            flags_atlas: 0,
            fill: [0; 4],
        },
        atlas_asset: asset_id,
        atlas_texture: texture,
        atlas_alpha_mode: SpriteAlphaEncoding::Premultiplied,
        atlas_filter_mode: FilterMode::Nearest,
        normal_map: None,
        normal_texture: None,
    };

    let sprites = vec![
        mk(atlas_a, Some(GpuTextureId::PLACEHOLDER)),
        mk(atlas_b, Some(GpuTextureId::PLACEHOLDER)),
        mk(atlas_a, Some(GpuTextureId::PLACEHOLDER)),
        mk(atlas_b, Some(GpuTextureId::PLACEHOLDER)),
        mk(atlas_a, Some(GpuTextureId::PLACEHOLDER)),
    ];
    let atlas_list = vec![atlas_a, atlas_b];

    let prepared = build_prepared_atlases(&sprites, &atlas_list);
    assert_eq!(prepared.len(), 2);
    assert_eq!(prepared[0].asset_id, atlas_a);
    assert_eq!(prepared[1].asset_id, atlas_b);
}

#[test]
fn build_prepared_atlases_emits_placeholder_for_unresolved_texture() {
    use crate::instance::SpriteInstance;
    let atlas = AssetId::new();
    let sprite = CollectedSprite {
        entity: acacia_core::Entity::new(0, 0),
        sort_key: 0,
        instance: SpriteInstance {
            affine2_row0: [0.0; 3],
            affine2_row1: [0.0; 3],
            region_uv: [0; 4],
            pivot: [0; 2],
            color: [0; 4],
            flags_atlas: 0,
            fill: [0; 4],
        },
        atlas_asset: atlas,
        atlas_texture: None,
        atlas_alpha_mode: SpriteAlphaEncoding::Straight,
        atlas_filter_mode: FilterMode::Linear,
        normal_map: None,
        normal_texture: None,
    };
    let prepared = build_prepared_atlases(&[sprite], &[atlas]);
    assert_eq!(prepared.len(), 1);
    assert_eq!(prepared[0].texture, GpuTextureId::PLACEHOLDER);
    assert!(matches!(prepared[0].alpha_mode, SpriteAlphaEncoding::Straight));
    assert_eq!(prepared[0].filter_mode, FilterMode::Linear);
}
