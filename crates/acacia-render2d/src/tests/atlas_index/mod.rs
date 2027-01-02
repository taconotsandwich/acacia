use super::*;
use crate::camera2d::{Camera2D, PixelsPerUnit, ScreenSize};
use crate::render_feature::collect_sprites;
use crate::renderer::SpriteRenderer;
use crate::sprite_asset::TextureAtlas;
use acacia_core::{Asset, FilterMode, Rect, Vector2};
use acacia_ecs::World;
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_loader::Handle;
use glam::Vec2;

fn sorted_asset_ids<const N: usize>() -> [AssetId; N] {
    let mut ids = std::array::from_fn(|_| AssetId::new());
    ids.sort_by_key(|id| id.value());
    ids
}

fn loaded<T: Asset>(id: AssetId, value: T) -> Handle<T> {
    let handle = Handle::new(id);
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, value);
    handle
}

#[test]
fn assigns_dense_indices_in_ascending_uuid_order() {
    let mut index = SpriteAtlasIndex::new();
    let [a, b, c] = sorted_asset_ids::<3>();

    // Register out of UUID order: c, a, b.
    assert_eq!(
        index.register(c, None, SpriteAlphaEncoding::Premultiplied, FilterMode::Nearest),
        0
    );
    assert_eq!(index.index_revision, 0);
    assert_eq!(index.metadata_revision, 1);

    assert_eq!(
        index.register(a, None, SpriteAlphaEncoding::Straight, FilterMode::Linear),
        0
    );
    assert_eq!(index.index_revision, 1);
    assert_eq!(index.metadata_revision, 2);

    assert_eq!(
        index.register(b, None, SpriteAlphaEncoding::Premultiplied, FilterMode::Nearest),
        1
    );
    assert_eq!(index.index_revision, 2);
    assert_eq!(index.metadata_revision, 3);

    assert_eq!(index.index_of(a), Some(0));
    assert_eq!(index.index_of(b), Some(1));
    assert_eq!(index.index_of(c), Some(2));
    assert_eq!(index.entries.len(), 3);
    assert_eq!(index.entries[0].asset_id, a);
    assert_eq!(index.entries[1].asset_id, b);
    assert_eq!(index.entries[2].asset_id, c);
}

#[test]
fn appending_larger_uuid_keeps_index_revision_unchanged() {
    let mut index = SpriteAtlasIndex::new();
    let [a, b] = sorted_asset_ids::<2>();

    assert_eq!(
        index.register(a, None, SpriteAlphaEncoding::Premultiplied, FilterMode::Nearest),
        0
    );
    assert_eq!(index.index_revision, 0);

    assert_eq!(
        index.register(b, None, SpriteAlphaEncoding::Premultiplied, FilterMode::Nearest),
        1
    );
    assert_eq!(index.index_revision, 0);
    assert_eq!(index.metadata_revision, 2);
    assert_eq!(index.index_of(a), Some(0));
    assert_eq!(index.index_of(b), Some(1));
}

#[test]
fn re_registering_updates_metadata_only_when_texture_or_alpha_changes() {
    let mut index = SpriteAtlasIndex::new();
    let [a] = sorted_asset_ids::<1>();
    let tex = GpuTextureId::from_parts(7, 1).unwrap();

    assert_eq!(
        index.register(a, None, SpriteAlphaEncoding::Premultiplied, FilterMode::Nearest),
        0
    );
    assert_eq!(index.entries[0].texture, GpuTextureId::PLACEHOLDER);
    assert_eq!(index.metadata_revision, 1);

    // Identical re-registration is a no-op.
    assert_eq!(
        index.register(a, None, SpriteAlphaEncoding::Premultiplied, FilterMode::Nearest),
        0
    );
    assert_eq!(index.metadata_revision, 1);

    // Texture upload resolves placeholder -> real texture.
    assert_eq!(
        index.register(a, Some(tex), SpriteAlphaEncoding::Premultiplied, FilterMode::Nearest),
        0
    );
    assert_eq!(index.entries[0].texture, tex);
    assert_eq!(index.metadata_revision, 2);
    assert_eq!(index.index_revision, 0);

    // Alpha mode change also bumps metadata revision.
    assert_eq!(
        index.register(a, Some(tex), SpriteAlphaEncoding::Straight, FilterMode::Nearest),
        0
    );
    assert_eq!(index.entries[0].alpha_mode, SpriteAlphaEncoding::Straight);
    assert_eq!(index.metadata_revision, 3);
    assert_eq!(index.index_revision, 0);

    // Filter mode change alone bumps metadata revision without shifting indices.
    assert_eq!(
        index.register(a, Some(tex), SpriteAlphaEncoding::Straight, FilterMode::Linear),
        0
    );
    assert_eq!(index.entries[0].filter_mode, FilterMode::Linear);
    assert_eq!(index.metadata_revision, 4);
    assert_eq!(index.index_revision, 0);
}

#[test]
fn entries_are_stored_in_ascending_uuid_index_order() {
    let mut index = SpriteAtlasIndex::new();
    let [a, b] = sorted_asset_ids::<2>();
    let tex_a = GpuTextureId::from_parts(11, 1).unwrap();
    let tex_b = GpuTextureId::from_parts(22, 1).unwrap();

    index.register(b, Some(tex_b), SpriteAlphaEncoding::Straight, FilterMode::Linear);
    index.register(a, Some(tex_a), SpriteAlphaEncoding::Premultiplied, FilterMode::Nearest);

    let entries = index.entries();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].asset_id, a);
    assert_eq!(entries[0].texture, tex_a);
    assert_eq!(entries[0].alpha_mode, SpriteAlphaEncoding::Premultiplied);
    assert_eq!(entries[0].filter_mode, FilterMode::Nearest);
    assert_eq!(entries[1].asset_id, b);
    assert_eq!(entries[1].texture, tex_b);
    assert_eq!(entries[1].alpha_mode, SpriteAlphaEncoding::Straight);
    assert_eq!(entries[1].filter_mode, FilterMode::Linear);
}

#[test]
fn collect_sprites_keeps_stable_atlas_index_when_earlier_atlas_culls_out() {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<SpriteRenderer>("SpriteRenderer");
    world.insert_resource(ScreenSize::new(800, 600));
    world.insert_resource(PixelsPerUnit::new(1.0));

    let [a_id, b_id] = sorted_asset_ids::<2>();
    let mut atlas_index = SpriteAtlasIndex::new();
    atlas_index.register(a_id, None, SpriteAlphaEncoding::Premultiplied, FilterMode::Nearest);
    atlas_index.register(b_id, None, SpriteAlphaEncoding::Premultiplied, FilterMode::Nearest);
    world.insert_resource(atlas_index);

    let atlas_a = loaded(
        a_id,
        TextureAtlas {
            width: 64,
            height: 64,
            ..Default::default()
        },
    );
    let atlas_b = loaded(
        b_id,
        TextureAtlas {
            width: 64,
            height: 64,
            ..Default::default()
        },
    );
    let sprite_a = loaded(
        AssetId::new(),
        crate::engine::sprite_from_atlas(
            atlas_a,
            Rect::from_min_max(Vector2::ZERO, Vector2::splat(32.0)),
            Vec2::splat(0.5),
            1.0,
        ),
    );
    let sprite_b = loaded(
        AssetId::new(),
        crate::engine::sprite_from_atlas(
            atlas_b,
            Rect::from_min_max(Vector2::ZERO, Vector2::splat(32.0)),
            Vec2::splat(0.5),
            1.0,
        ),
    );

    // Put atlas A off-screen and atlas B on-screen.
    let e_a = world.spawn();
    world.add_component(e_a, crate::engine::sprite_renderer_from_handle(sprite_a));
    world.add_component(
        e_a,
        acacia_ecs::engine::world_transform_2d(Vec2::new(5000.0, 0.0), 0.0, glam::Vec2::ONE),
    );
    let e_b = world.spawn();
    world.add_component(e_b, crate::engine::sprite_renderer_from_handle(sprite_b));
    world.add_component(e_b, WorldTransform2D::default());

    let cam = world.spawn();
    world.add_component(cam, Camera2D::default());
    world.add_component(cam, WorldTransform2D::default());

    let frame = collect_sprites(&world);
    assert_eq!(frame.sprites.len(), 1);
    assert_eq!(frame.atlases, vec![b_id]);
    assert_eq!(acacia_render::sort_key::decode_atlas(frame.sprites[0].sort_key), 1);
    assert_eq!(
        crate::instance::unpack_atlas_index(frame.sprites[0].instance.flags_atlas),
        1
    );
}

#[test]
fn refresh_placeholder_textures_updates_only_unresolved_atlases() {
    let mut index = SpriteAtlasIndex::new();
    let [a, b] = sorted_asset_ids::<2>();
    let tex_a = GpuTextureId::from_parts(3, 1).unwrap();
    let tex_b = GpuTextureId::from_parts(4, 1).unwrap();

    index.register(a, None, SpriteAlphaEncoding::Premultiplied, FilterMode::Nearest);
    index.register(b, Some(tex_b), SpriteAlphaEncoding::Straight, FilterMode::Linear);
    let rev = index.metadata_revision();

    let mut uploaded = SpriteAtlasTextures::new();
    assert!(!index.refresh_placeholder_textures(&uploaded));
    assert_eq!(index.metadata_revision(), rev);

    uploaded.insert(a, tex_a);
    assert!(index.refresh_placeholder_textures(&uploaded));
    assert_eq!(index.metadata_revision(), rev + 1);
    assert_eq!(index.entries()[0].texture, tex_a);
    assert_eq!(index.entries()[1].texture, tex_b);
    assert_eq!(index.index_revision(), 0);

    // Second refresh is a no-op once resolved.
    assert!(!index.refresh_placeholder_textures(&uploaded));
    assert_eq!(index.metadata_revision(), rev + 1);
}

#[test]
fn normal_index_reserves_slot_zero_and_tracks_revisions() {
    let mut normals = SpriteNormalIndex::new();
    assert_eq!(normals.textures(), &[GpuTextureId::PLACEHOLDER]);
    assert_eq!(normals.metadata_revision, 0);

    let [a, b] = sorted_asset_ids::<2>();
    let tex_a1 = GpuTextureId::from_parts(10, 1).unwrap();
    let tex_a2 = GpuTextureId::from_parts(11, 1).unwrap();
    let tex_b = GpuTextureId::from_parts(12, 1).unwrap();

    assert_eq!(normals.register(a, tex_a1), 1);
    assert_eq!(normals.metadata_revision, 1);
    assert_eq!(normals.register(a, tex_a1), 1);
    assert_eq!(normals.metadata_revision, 1);

    assert_eq!(normals.register(b, tex_b), 2);
    assert_eq!(normals.metadata_revision, 2);

    assert_eq!(normals.register(a, tex_a2), 1);
    assert_eq!(normals.metadata_revision, 3);
    assert_eq!(normals.textures(), &[GpuTextureId::PLACEHOLDER, tex_a2, tex_b]);
}

#[test]
fn atlas_index_clamps_at_16_bit_instance_capacity() {
    let mut index = SpriteAtlasIndex::new();
    let max_entries = (INSTANCE_ATLAS_MASK as usize) + 1;
    let mut ids: Vec<AssetId> = (0..=max_entries).map(|_| AssetId::new()).collect();
    ids.sort_by_key(|id| id.value());
    let overflow = ids.pop().expect("largest asset id");
    index.entries = ids
        .into_iter()
        .map(|asset_id| AtlasEntry {
            asset_id,
            texture: GpuTextureId::PLACEHOLDER,
            alpha_mode: SpriteAlphaEncoding::Premultiplied,
            filter_mode: FilterMode::Nearest,
        })
        .collect();
    let assigned = index.register(overflow, None, SpriteAlphaEncoding::Premultiplied, FilterMode::Nearest);
    assert_eq!(assigned, INSTANCE_ATLAS_MASK);
    assert_eq!(index.index_of(overflow), Some(INSTANCE_ATLAS_MASK));
}
