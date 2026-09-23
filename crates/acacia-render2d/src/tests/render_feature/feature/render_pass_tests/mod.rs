use super::*;

fn sprite(sort_key: u64, atlas: AssetId) -> CollectedSprite {
    CollectedSprite {
        sort_key,
        instance: crate::instance::SpriteInstance {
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
        atlas_alpha_mode: crate::sprite_asset::AlphaMode::Premultiplied,
        normal_map: None,
        normal_texture: None,
    }
}

#[test]
fn sprite_batches_stop_at_sort_boundaries_for_contributor_interleaving() {
    let atlas = AssetId::new();
    let sprites = [sprite(10, atlas), sprite(20, atlas)];
    let mut draws = Vec::new();
    collect_sprite_batches(&sprites, false, &mut draws);

    assert_eq!(draws.len(), 2);
    assert_eq!(draws[0].sort_key, 10);
    assert_eq!(draws[1].sort_key, 20);
}
