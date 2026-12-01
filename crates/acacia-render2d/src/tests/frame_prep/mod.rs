use super::*;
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
fn upload_payload_changed_skips_identical_bytes() {
    let mut buffer = SpriteInstanceBuffer::new();
    assert!(buffer.upload_payload_changed(&[1, 2, 3]));
    assert!(!buffer.upload_payload_changed(&[1, 2, 3]));
    assert!(buffer.upload_payload_changed(&[1, 2, 4]));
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
        normal_map: None,
        normal_texture: None,
    };

    // Sprites: A, B, A, B, A — multiple references to each atlas.
    let sprites = vec![
        mk(atlas_a, Some(TextureHandle::PLACEHOLDER)),
        mk(atlas_b, Some(TextureHandle::PLACEHOLDER)),
        mk(atlas_a, Some(TextureHandle::PLACEHOLDER)),
        mk(atlas_b, Some(TextureHandle::PLACEHOLDER)),
        mk(atlas_a, Some(TextureHandle::PLACEHOLDER)),
    ];
    // atlas_list order: A first, then B (matches first-encounter order).
    let atlas_list = vec![atlas_a, atlas_b];

    let prepared = build_prepared_atlases(&sprites, &atlas_list);
    assert_eq!(prepared.len(), 2);
    assert_eq!(prepared[0].asset_id, atlas_a);
    assert_eq!(prepared[1].asset_id, atlas_b);
}

#[test]
fn build_prepared_atlases_reuses_metadata_scratch() {
    use crate::instance::SpriteInstance;
    let atlas_a = AssetId::new();
    let atlas_b = AssetId::new();
    let atlas_c = AssetId::new();
    let mk = |asset_id| CollectedSprite {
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
        atlas_texture: Some(TextureHandle::PLACEHOLDER),
        atlas_alpha_mode: SpriteAlphaEncoding::Premultiplied,
        normal_map: None,
        normal_texture: None,
    };
    let sprites = vec![mk(atlas_a), mk(atlas_b), mk(atlas_a), mk(atlas_c)];
    let atlas_list = vec![atlas_a, atlas_b, atlas_c];
    let mut output = Vec::new();
    let mut metadata = HashMap::new();

    build_prepared_atlases_into(&sprites, &atlas_list, &mut output, &mut metadata);
    let output_capacity = output.capacity();
    let metadata_capacity = metadata.capacity();
    assert_eq!(output.len(), 3);
    assert!(output_capacity >= 3);
    assert!(metadata_capacity >= 3);
    assert!(metadata.is_empty());

    build_prepared_atlases_into(&sprites, &atlas_list, &mut output, &mut metadata);
    assert_eq!(output.len(), 3);
    assert_eq!(output.capacity(), output_capacity);
    assert_eq!(metadata.capacity(), metadata_capacity);
    assert!(metadata.is_empty());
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
        atlas_texture: None, // GPU upload hasn't completed
        atlas_alpha_mode: SpriteAlphaEncoding::Straight,
        normal_map: None,
        normal_texture: None,
    };
    let prepared = build_prepared_atlases(&[sprite], &[atlas]);
    assert_eq!(prepared.len(), 1);
    assert_eq!(prepared[0].texture, TextureHandle::PLACEHOLDER);
    // Alpha mode is preserved even when texture is missing — the
    // render feature uses it to pick the pipeline once the texture
    // eventually loads.
    assert!(matches!(prepared[0].alpha_mode, SpriteAlphaEncoding::Straight));
}

#[test]
fn resolves_sprite_normal_map_via_bindings() {
    use crate::instance::SpriteInstance;
    use acacia_image::Texture;
    use acacia_loader::Handle;

    let atlas = AssetId::new();
    let normal_image_id = AssetId::new();
    let normal_handle = Handle::<Texture>::new(normal_image_id);
    let sprite_with_normal = CollectedSprite {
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
        atlas_texture: Some(TextureHandle::PLACEHOLDER),
        atlas_alpha_mode: SpriteAlphaEncoding::Premultiplied,
        normal_map: Some(normal_handle),
        normal_texture: None,
    };

    let mut bindings = SpriteNormalMapBindings::new();
    let normal_texture = TextureHandle::PLACEHOLDER;
    bindings.insert(normal_image_id, normal_texture);

    let mut sprites = [sprite_with_normal];
    resolve_sprite_normal_textures(&mut sprites, Some(&bindings));
    assert_eq!(
        sprites[0].normal_texture,
        Some(normal_texture),
        "normal_texture should be resolved from SpriteNormalMapBindings"
    );
}

#[test]
fn leaves_sprite_normal_none_without_normal_map() {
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
        atlas_texture: Some(TextureHandle::PLACEHOLDER),
        atlas_alpha_mode: SpriteAlphaEncoding::Premultiplied,
        normal_map: None,
        normal_texture: None,
    };

    let bindings = SpriteNormalMapBindings::new();
    let mut sprites = [sprite];
    resolve_sprite_normal_textures(&mut sprites, Some(&bindings));
    assert!(
        sprites[0].normal_texture.is_none(),
        "sprite without normal_map should yield normal_texture = None"
    );
}
