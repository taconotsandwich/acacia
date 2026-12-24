use acacia_core::{Asset, Color, Rect};
use acacia_ecs::world::World;
use acacia_ecs::{Active, Component, RenderLayers};
use acacia_gpu::GpuTextureId;
use acacia_loader::Handle;

use crate::atlas_index::SpriteNormalIndex;
use crate::atlas_upload::SpriteAtlasTextures;
use crate::effective_sprite::{EffectiveSpriteContributor, EffectiveSpriteRegistry};
use crate::instance::{unpack_atlas_index, unpack_flip_x, unpack_flip_y};
use crate::parallax::ParallaxOffset;
use crate::sort::{IsometricSort, YSort};

use super::*;

#[derive(Component)]
#[component(clone = never)]
struct OverrideMarker(Option<Handle<Sprite>>);

fn resolve_override(world: &World, entity: Entity) -> Option<Handle<Sprite>> {
    world
        .query_one::<&OverrideMarker, Active, ()>(entity)
        .and_then(|row| row.get().0.clone())
}

fn loaded<T: Asset>(id: AssetId, value: T) -> Handle<T> {
    let handle = Handle::new(id);
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, value);
    handle
}

fn sorted_asset_ids<const N: usize>() -> [AssetId; N] {
    let mut ids = std::array::from_fn(|_| AssetId::new());
    ids.sort_by_key(|id| id.value());
    ids
}

fn base_world() -> World {
    let mut world = World::new();
    world.register_component::<SpriteRenderer>("SpriteRenderer");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<ParallaxOffset>("ParallaxOffset");
    world.register_component::<RenderLayers>("RenderLayers");
    world.register_component::<YSort>("YSort");
    world.register_component::<IsometricSort>("IsometricSort");
    world.register_component::<OverrideMarker>("OverrideMarker");
    world
}

fn make_sprite(atlas_id: AssetId, tex: Option<GpuTextureId>, alpha: SpriteAlphaEncoding) -> Handle<Sprite> {
    let atlas = loaded(
        atlas_id,
        TextureAtlas {
            gpu_texture: tex,
            width: 64,
            height: 64,
            alpha_mode: alpha,
            ..Default::default()
        },
    );
    loaded(
        AssetId::new(),
        Sprite::from_atlas(
            atlas,
            Rect::from_min_max(Vec2::ZERO, Vec2::splat(32.0)),
            Vec2::splat(0.5),
            1.0,
        ),
    )
}

#[test]
fn encode_sort_meta_packs_every_field() {
    let meta = encode_sort_meta(7, -3, true, SORT_MODE_ISO, true, true, true);
    assert_eq!(meta & 0xFF, 7);
    assert_eq!((meta >> 8) & 0xFFFF, u32::from(acacia_render::sort_key::bias_order(-3)));
    assert_eq!((meta >> 24) & 1, 1);
    assert_eq!((meta >> SORT_MODE_SHIFT) & 3, SORT_MODE_ISO);
    assert_eq!((meta >> ALPHA_STRAIGHT_BIT) & 1, 1);
    assert_ne!(meta & FLAG_VISIBLE, 0);
    assert_ne!(meta & FLAG_ATLAS_READY, 0);

    let clear = encode_sort_meta(0, 0, false, SORT_MODE_NONE, false, false, false);
    assert_eq!(clear & 0xFF, 0);
    assert_eq!((clear >> 24) & 1, 0);
    assert_eq!((clear >> SORT_MODE_SHIFT) & 3, SORT_MODE_NONE);
    assert_eq!((clear >> ALPHA_STRAIGHT_BIT) & 1, 0);
    assert_eq!(clear & FLAG_VISIBLE, 0);
    assert_eq!(clear & FLAG_ATLAS_READY, 0);
}

#[test]
fn sort_mode_for_matches_ysort_priority_over_iso() {
    assert_eq!(sort_mode_for(false, false), SORT_MODE_NONE);
    assert_eq!(sort_mode_for(true, false), SORT_MODE_YSORT);
    assert_eq!(sort_mode_for(false, true), SORT_MODE_ISO);
    assert_eq!(sort_mode_for(true, true), SORT_MODE_YSORT);
}

#[test]
fn encode_slice_boundary_key_unpacks_exact_u128_fields() {
    let key = acacia_render::sort_key::encode(5, true, -12, -42.5, 0x12_3456, 0x7FFF);
    let b = encode_slice_boundary_key(key);
    assert_eq!(b[0], ((key >> 64) & 0xFFFF_FFFF) as u32);
    assert_eq!(b[1], ((key >> 32) & 0xFFFF_FFFF) as u32);
    assert_eq!(b[2], ((key >> 15) & 0x1_FFFF) as u32);
    assert_eq!(b[3], 0x7FFF);
}

#[test]
fn next_table_capacity_grows_in_powers_of_two_from_64() {
    assert_eq!(next_table_capacity(0, 1), 64);
    assert_eq!(next_table_capacity(0, 64), 64);
    assert_eq!(next_table_capacity(64, 65), 128);
    assert_eq!(next_table_capacity(128, 100), 128);
}

#[test]
fn coalesce_dirty_ranges_sorts_dedups_and_merges_adjacent() {
    let mut dirty = vec![7, 3, 4, 3, 9, 5, 1];
    let mut out = Vec::new();
    coalesce_dirty_ranges(&mut dirty, &mut out);
    assert_eq!(out, vec![(1, 2), (3, 6), (7, 8), (9, 10)]);

    let mut empty: Vec<u32> = Vec::new();
    coalesce_dirty_ranges(&mut empty, &mut out);
    assert!(out.is_empty());
}

#[test]
fn build_gpu_sprite_record_populates_affine_uv_flags_and_previous() {
    let [atlas_id] = sorted_asset_ids::<1>();
    let sprite = make_sprite(atlas_id, None, SpriteAlphaEncoding::Straight);
    let sprite_ref = sprite.get().unwrap();
    let atlas_ref = sprite_ref.atlas.get().unwrap();
    let entity = Entity::new(42, 3);
    let mut renderer = SpriteRenderer::new(sprite.clone())
        .with_sort_layer(2)
        .with_order(5)
        .with_color(Color::new(1.0, 0.5, 0.25, 0.5));
    renderer.flags.set(crate::renderer::FLAG_FLIP_X, true);
    renderer.flags.set(crate::renderer::FLAG_FLIP_Y, false);
    let tx = acacia_ecs::engine::world_transform_2d(Vec2::new(10.0, 20.0), 0.0, Vec2::new(2.0, 3.0));
    let prev = ([1.0, 0.0, -5.0], [0.0, 1.0, -6.0], 0x1234_5678);
    let rec = build_gpu_sprite_record(
        entity,
        &renderer,
        &tx,
        Vec2::new(4.0, -2.0),
        0b101,
        SORT_MODE_YSORT,
        &sprite_ref,
        &atlas_ref,
        9,
        true,
        4,
        Some(prev),
    );
    assert_eq!(rec.r0, [64.0, 0.0, 14.0]);
    assert_eq!(rec.r1, [0.0, 96.0, 18.0]);
    assert_eq!(rec.sort_pos_x, 10.0);
    assert_eq!(rec.sort_pos_y, 20.0);
    assert_eq!(rec.layer_mask, 0b101);
    assert_eq!(rec.entity_index, 42);
    assert_eq!(rec.entity_gen, 3);
    assert!(unpack_flip_x(rec.flags_atlas));
    assert!(!unpack_flip_y(rec.flags_atlas));
    assert_eq!(unpack_atlas_index(rec.flags_atlas), 9);
    assert_eq!(rec.normal_index, 4);
    assert_eq!(rec.prev_r0, prev.0);
    assert_eq!(rec.prev_r1, prev.1);
    assert_eq!(rec.prev_pivot_packed, prev.2);
}

#[test]
fn sync_cpu_tracks_changes_removals_slot_reuse_and_layer_counts() {
    let mut world = base_world();
    let [atlas_a, atlas_b] = sorted_asset_ids::<2>();
    let tex_a = GpuTextureId::from_parts(1, 1).unwrap();
    let tex_b = GpuTextureId::from_parts(2, 1).unwrap();
    let sprite_a = make_sprite(atlas_a, Some(tex_a), SpriteAlphaEncoding::Premultiplied);
    let sprite_b = make_sprite(atlas_b, Some(tex_b), SpriteAlphaEncoding::Straight);

    let e1 = world.spawn();
    world.add_component(e1, SpriteRenderer::new(sprite_a.clone()));
    world.add_component(e1, WorldTransform2D::default());

    let e2 = world.spawn();
    world.add_component(e2, SpriteRenderer::new(sprite_b));
    world.add_component(e2, WorldTransform2D::default());
    world.add_component(e2, RenderLayers(1 << 1));

    let mut table = SpriteGpuTable::new();
    let mut atlases = SpriteAtlasIndex::new();
    let mut normals = SpriteNormalIndex::new();

    // Initial sync populates both slots.
    table.sync_cpu(&mut world, &mut atlases, &mut normals, true);
    assert_eq!(table.live_count(), 2);
    assert_eq!(table.high_water(), 2);
    assert_eq!(table.live_count_for_mask(1), 1);
    assert_eq!(table.live_count_for_mask(1 << 1), 1);
    assert_eq!(table.live_count_for_mask(0b11), 2);
    assert_eq!(table.live_count_for_mask(0), 0);

    let mut prepared = Vec::new();
    table.write_prepared_atlases_for_mask(&atlases, 1, &mut prepared);
    assert_eq!(prepared.len(), 1);
    assert_eq!(prepared[0].asset_id, atlas_a);
    table.write_prepared_atlases_for_mask(&atlases, 1 << 1, &mut prepared);
    assert_eq!(prepared.len(), 1);
    assert_eq!(prepared[0].asset_id, atlas_b);
    table.write_prepared_atlases_for_mask(&atlases, 0b11, &mut prepared);
    assert_eq!(prepared.len(), 2);

    // Unchanged frame produces zero dirty slots.
    table.clear_dirty_slots();
    table.sync_cpu(&mut world, &mut atlases, &mut normals, true);
    assert_eq!(table.dirty_slot_count(), 0);

    // Move e1: only e1's slot is dirty and preserves previous transform.
    let mut global = world.get_component_mut::<WorldTransform2D>(e1).unwrap();
    *global = acacia_ecs::engine::world_transform_2d(Vec2::new(12.0, 4.0), global.rotation(), global.scale());
    table.sync_cpu(&mut world, &mut atlases, &mut normals, true);
    assert_eq!(table.dirty_slot_count(), 1);
    let slot_e1 = *table.entity_to_slot.get(&e1).unwrap() as usize;
    assert_eq!(table.records()[slot_e1].r0[2], 12.0);
    assert_eq!(table.records()[slot_e1].prev_r0[2], 0.0);

    // Second view in same frame (`advance_motion_history = false`) keeps prev_r0.
    table.clear_dirty_slots();
    table.sync_cpu(&mut world, &mut atlases, &mut normals, false);
    assert_eq!(table.dirty_slot_count(), 0);
    assert_eq!(table.records()[slot_e1].prev_r0[2], 0.0);

    // Next frame settles prev_r0 to r0.
    table.sync_cpu(&mut world, &mut atlases, &mut normals, true);
    assert_eq!(table.dirty_slot_count(), 1);
    assert_eq!(table.records()[slot_e1].prev_r0[2], 12.0);

    // Despawn e1 frees its slot and decrements counts; new entity reuses it.
    assert!(world.despawn(e1));
    table.clear_dirty_slots();
    table.sync_cpu(&mut world, &mut atlases, &mut normals, true);
    assert_eq!(table.live_count(), 1);
    assert_eq!(table.live_count_for_mask(1), 0);
    assert_eq!(table.records()[slot_e1].layer_mask, 0);

    let e3 = world.spawn();
    world.add_component(e3, SpriteRenderer::new(sprite_a));
    world.add_component(e3, WorldTransform2D::default());
    table.sync_cpu(&mut world, &mut atlases, &mut normals, true);
    assert_eq!(table.live_count(), 2);
    assert_eq!(table.high_water(), 2);
    assert_eq!(*table.entity_to_slot.get(&e3).unwrap() as usize, slot_e1);
}

#[test]
fn a_sprite_renderer_set_in_place_reaches_its_record_and_no_other() {
    let mut world = base_world();
    let [atlas] = sorted_asset_ids::<1>();
    let texture = GpuTextureId::from_parts(1, 1).unwrap();
    let sprite = make_sprite(atlas, Some(texture), SpriteAlphaEncoding::Premultiplied);
    let [flipped, kept] = [(); 2].map(|()| {
        let entity = world.spawn();
        world.add_component(entity, SpriteRenderer::new(sprite.clone()));
        world.add_component(entity, WorldTransform2D::default());
        entity
    });
    let mut table = SpriteGpuTable::new();
    let mut atlases = SpriteAtlasIndex::new();
    let mut normals = SpriteNormalIndex::new();
    table.sync_cpu(&mut world, &mut atlases, &mut normals, true);
    table.clear_dirty_slots();
    table.sync_cpu(&mut world, &mut atlases, &mut normals, true);
    assert_eq!(table.dirty_slot_count(), 0);

    world
        .get_component_mut::<SpriteRenderer>(flipped)
        .unwrap()
        .set_flip_x(true);
    table.sync_cpu(&mut world, &mut atlases, &mut normals, true);

    assert_eq!(table.dirty_slot_count(), 1);
    let flip_x = |entity| {
        let slot = *table.entity_to_slot.get(&entity).unwrap() as usize;
        unpack_flip_x(table.records()[slot].flags_atlas)
    };
    assert!(flip_x(flipped));
    assert!(!flip_x(kept));
}

#[test]
fn sync_cpu_refreshes_effective_sprite_and_placeholder_atlas() {
    let mut world = base_world();
    let [atlas_a, atlas_b] = sorted_asset_ids::<2>();
    let tex_a = GpuTextureId::from_parts(5, 1).unwrap();
    let tex_b = GpuTextureId::from_parts(6, 1).unwrap();
    let sprite_authored = make_sprite(atlas_b, None, SpriteAlphaEncoding::Premultiplied);
    let sprite_override = make_sprite(atlas_a, Some(tex_a), SpriteAlphaEncoding::Straight);

    let mut registry = EffectiveSpriteRegistry::new();
    registry.register(EffectiveSpriteContributor::new(
        "test.override",
        ComponentTypeId::of::<OverrideMarker>(),
        resolve_override,
    ));
    world.insert_resource(registry);

    let entity = world.spawn();
    world.add_component(entity, SpriteRenderer::new(sprite_authored));
    world.add_component(entity, WorldTransform2D::default());
    world.add_component(entity, OverrideMarker(None));

    let mut table = SpriteGpuTable::new();
    let mut atlases = SpriteAtlasIndex::new();
    let mut normals = SpriteNormalIndex::new();

    // Initially uses authored atlas_b which has no GPU texture yet.
    table.sync_cpu(&mut world, &mut atlases, &mut normals, true);
    assert_eq!(table.records()[0].sort_meta & FLAG_ATLAS_READY, 0);
    assert_eq!(unpack_atlas_index(table.records()[0].flags_atlas), 0);

    // Upload atlas_b via SpriteAtlasTextures: slot becomes ready.
    let mut uploaded = SpriteAtlasTextures::new();
    uploaded.insert(atlas_b, tex_b);
    world.insert_resource(uploaded);
    table.clear_dirty_slots();
    table.sync_cpu(&mut world, &mut atlases, &mut normals, true);
    assert_ne!(table.records()[0].sort_meta & FLAG_ATLAS_READY, 0);
    assert_eq!(table.dirty_slot_count(), 1);

    // Activate effective-sprite override pointing to atlas_a (smaller UUID -> index 0).
    world.get_component_mut::<OverrideMarker>(entity).unwrap().0 = Some(sprite_override);
    table.clear_dirty_slots();
    table.sync_cpu(&mut world, &mut atlases, &mut normals, true);
    assert_eq!(unpack_atlas_index(table.records()[0].flags_atlas), 0);
    assert_ne!((table.records()[0].sort_meta >> ALPHA_STRAIGHT_BIT) & 1, 0);

    // Clear override: returns to authored atlas_b (now at index 1).
    world.get_component_mut::<OverrideMarker>(entity).unwrap().0 = None;
    table.clear_dirty_slots();
    table.sync_cpu(&mut world, &mut atlases, &mut normals, true);
    assert_eq!(unpack_atlas_index(table.records()[0].flags_atlas), 1);
    assert_eq!((table.records()[0].sort_meta >> ALPHA_STRAIGHT_BIT) & 1, 0);
}

#[test]
fn pack_u8x4_packs_bytes_little_endian() {
    assert_eq!(pack_u8x4([0x12, 0x34, 0x56, 0x78]), 0x7856_3412);
    assert_eq!(pack_u8x4([0xFF, 0x00, 0x80, 0x01]), 0x0180_00FF);
}

#[test]
fn normal_bindings_generation_change_marks_normal_mapped_slot_dirty() {
    use crate::frame_prep::SpriteNormalMapBindings;

    let mut world = base_world();
    let atlas = loaded(
        AssetId::new(),
        TextureAtlas {
            gpu_texture: Some(GpuTextureId::from_parts(5, 1).unwrap()),
            width: 64,
            height: 64,
            alpha_mode: SpriteAlphaEncoding::Premultiplied,
            ..Default::default()
        },
    );
    let mut inner = Sprite::from_atlas(
        atlas,
        Rect::from_min_max(Vec2::ZERO, Vec2::splat(32.0)),
        Vec2::splat(0.5),
        1.0,
    );
    // AssetId::NIL zeros uuid bits and index=1 sits in bit 33, isolating the generation XOR from bitwise-AND loss.
    inner.normal_map = Some(Handle::new(AssetId::NIL));
    let sprite = loaded(AssetId::new(), inner);

    let entity = world.spawn();
    world.add_component(entity, SpriteRenderer::new(sprite));
    world.add_component(entity, WorldTransform2D::default());

    let mut bindings = SpriteNormalMapBindings::new();
    bindings.insert(AssetId::NIL, GpuTextureId::from_parts(1, 1).unwrap());
    world.insert_resource(bindings);

    let mut table = SpriteGpuTable::new();
    let mut atlases = SpriteAtlasIndex::new();
    let mut normals = SpriteNormalIndex::new();
    table.sync_cpu(&mut world, &mut atlases, &mut normals, true);
    assert_eq!(table.dirty_slot_count(), 1);

    table.clear_dirty_slots();
    world
        .get_resource_mut::<SpriteNormalMapBindings>()
        .unwrap()
        .insert(AssetId::NIL, GpuTextureId::from_parts(1, 2).unwrap());
    table.sync_cpu(&mut world, &mut atlases, &mut normals, true);
    assert_eq!(table.dirty_slot_count(), 1);
}
