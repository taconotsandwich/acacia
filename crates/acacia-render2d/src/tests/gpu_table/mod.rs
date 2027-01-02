use acacia_app::{SortLayer, SortOrder};
use acacia_core::engine::EntityBits;
use acacia_core::{Asset, Color, Rect, Vector2, Vector4};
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
        crate::engine::sprite_from_atlas(
            atlas,
            Rect::from_min_max(Vector2::ZERO, Vector2::splat(32.0)),
            Vec2::splat(0.5),
            1.0,
        ),
    )
}

#[test]
fn encode_sort_meta_packs_every_field() {
    let meta = encode_sort_meta(
        SortLayer::new(7),
        SortOrder::new(-3),
        true,
        SORT_MODE_ISO,
        true,
        true,
        true,
    );
    assert_eq!(meta & 0xFF, 7);
    assert_eq!(
        (meta >> 8) & 0xFFFF,
        u32::from(acacia_render::sort_key::bias_order(SortOrder::new(-3)))
    );
    assert_eq!((meta >> 24) & 1, 1);
    assert_eq!((meta >> SORT_MODE_SHIFT) & 3, SORT_MODE_ISO);
    assert_eq!((meta >> ALPHA_STRAIGHT_BIT) & 1, 1);
    assert_ne!(meta & FLAG_VISIBLE, 0);
    assert_ne!(meta & FLAG_ATLAS_READY, 0);

    let clear = encode_sort_meta(
        SortLayer::new(0),
        SortOrder::new(0),
        false,
        SORT_MODE_NONE,
        false,
        false,
        false,
    );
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
    let key = acacia_render::sort_key::encode(SortLayer::new(5), true, SortOrder::new(-12), -42.5, 0x12_3456, 0x7FFF);
    let b = encode_slice_boundary_key(key);
    assert_eq!(b[0], ((key >> 64) & 0xFFFF_FFFF) as u32);
    assert_eq!(b[1], ((key >> 32) & 0xFFFF_FFFF) as u32);
    assert_eq!(b[2], ((((key >> 15) & 0x1_FFFF) as u32) << 15) | 0x7FFF);
    assert_eq!(b[3], u32::MAX);

    let untagged = acacia_render::sort_key::encode(SortLayer::new(5), false, SortOrder::new(-12), -42.5, 0x12_3456, 0);
    let b0 = encode_slice_boundary_key(untagged);
    assert_eq!(b0[2], (((untagged >> 15) & 0x1_FFFF) as u32) << 15);
    assert_eq!(b0[3], 0);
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
    let mut renderer = crate::engine::sprite_renderer_from_handle(sprite.clone())
        .with_sort_layer(SortLayer::new(2))
        .with_sort_order(SortOrder::new(5))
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
    world.add_component(e1, crate::engine::sprite_renderer_from_handle(sprite_a.clone()));
    world.add_component(e1, WorldTransform2D::default());

    let e2 = world.spawn();
    world.add_component(e2, crate::engine::sprite_renderer_from_handle(sprite_b));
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
    *global = acacia_ecs::engine::world_transform_2d(Vec2::new(12.0, 4.0), global.rotation(), global.scale().to_glam());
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
    world.add_component(e3, crate::engine::sprite_renderer_from_handle(sprite_a));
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
        world.add_component(entity, crate::engine::sprite_renderer_from_handle(sprite.clone()));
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
    world.add_component(entity, crate::engine::sprite_renderer_from_handle(sprite_authored));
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
    let mut inner = crate::engine::sprite_from_atlas(
        atlas,
        Rect::from_min_max(Vector2::ZERO, Vector2::splat(32.0)),
        Vec2::splat(0.5),
        1.0,
    );
    // AssetId::NIL zeros uuid bits and index=1 sits in bit 33, isolating the generation XOR from bitwise-AND loss.
    inner.normal_map = Some(Handle::new(AssetId::NIL));
    let sprite = loaded(AssetId::new(), inner);

    let entity = world.spawn();
    world.add_component(entity, crate::engine::sprite_renderer_from_handle(sprite));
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

#[test]
fn visual_pose_2d_updates_interpolated_parent_and_child_slots_across_overstep_frames() {
    use acacia_ecs::engine::{PreviousPoseReader2D, PreviousPoseWatch2D, world_transform_2d};
    use acacia_ecs::{Added, Changed, Children, FixedTimestep, Parent, Transform2D};

    #[derive(Component, Clone, Copy)]
    struct TestBody(bool);

    #[derive(Component, Clone, Copy)]
    struct TestPrev(WorldTransform2D);

    fn read_prev(world: &World, entity: Entity) -> Option<WorldTransform2D> {
        let row = world.query_one::<(&TestBody, &TestPrev), Active, ()>(entity)?;
        let (body, prev) = row.get();
        body.0.then_some(prev.0)
    }

    fn poll_prev(world: &World, watch: &mut PreviousPoseWatch2D) -> bool {
        let mut any = false;
        world.query_each_tracked::<Entity, Active, Added<TestBody>>(&mut watch.driver_added, |_| any = true);
        world.query_each_tracked::<Entity, Active, Changed<TestBody>>(&mut watch.driver_changed, |_| any = true);
        world.query_each_tracked::<Entity, Active, Added<TestPrev>>(&mut watch.previous_added, |_| any = true);
        world.query_each_tracked::<Entity, Active, Changed<TestPrev>>(&mut watch.previous_changed, |_| any = true);
        any
    }

    let mut world = base_world();
    world.register_component::<Transform2D>("Transform2D");
    world.register_component::<TestBody>("TestBody");
    world.register_component::<TestPrev>("TestPrev");
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    PreviousPoseReader2D::register::<TestBody, TestPrev>(&mut world, read_prev, poll_prev);

    let tex = Some(GpuTextureId::from_parts(3, 1).unwrap());
    let sprite = make_sprite(AssetId::new(), tex, SpriteAlphaEncoding::Premultiplied);

    let mut fixed = FixedTimestep::with_fixed_delta(0.1);
    fixed.accumulator = 0.025; // alpha = 0.25
    world.insert_resource(fixed);

    let parent = world.spawn();
    let prev = world_transform_2d(Vec2::new(0.0, 0.0), 0.0, Vec2::ONE);
    let curr = world_transform_2d(Vec2::new(20.0, 0.0), 0.0, Vec2::ONE);
    world.add_component(parent, crate::engine::sprite_renderer_from_handle(sprite.clone()));
    world.add_component(
        parent,
        Transform2D::identity().with_local_position(Vector2::new(20.0, 0.0)),
    );
    world.add_component(parent, curr);
    world.add_component(parent, TestBody(true));
    world.add_component(parent, TestPrev(prev));

    let child = world.spawn();
    let child_local = Transform2D::identity().with_local_position(Vector2::new(3.0, 0.0));
    world.add_component(child, crate::engine::sprite_renderer_from_handle(sprite.clone()));
    world.add_component(child, child_local);
    world.add_component(child, curr.combined_with_local(&child_local));
    world.set_parent(child, parent);

    let static_entity = world.spawn();
    world.add_component(static_entity, crate::engine::sprite_renderer_from_handle(sprite));
    world.add_component(static_entity, world_transform_2d(Vec2::new(100.0, 0.0), 0.0, Vec2::ONE));

    let mut table = SpriteGpuTable::new();
    let mut atlases = SpriteAtlasIndex::new();
    let mut normals = SpriteNormalIndex::new();

    let rec_of = |table: &SpriteGpuTable, e: Entity| -> GpuSpriteRecord {
        *table
            .records()
            .iter()
            .find(|r| r.entity_index == e.index() && r.entity_gen == e.generation())
            .expect("live sprite record for entity")
    };

    table.sync_cpu(&mut world, &mut atlases, &mut normals, true);
    assert!((rec_of(&table, parent).r0[2] - 5.0).abs() < 1e-4);
    assert!((rec_of(&table, child).r0[2] - 8.0).abs() < 1e-4);
    assert!((rec_of(&table, static_entity).r0[2] - 100.0).abs() < 1e-4);

    // Advance overstep accumulator WITHOUT running FixedUpdate (no Changed<WorldTransform2D>).
    // Only the interpolated parent + child slots (2 slots) must be dirtied; static slot stays clean.
    table.clear_dirty_slots();
    world.resource_mut::<FixedTimestep>().accumulator = 0.075; // alpha = 0.75
    table.sync_cpu(&mut world, &mut atlases, &mut normals, true);
    assert_eq!(table.dirty_slot_count(), 2);
    assert!((rec_of(&table, parent).r0[2] - 15.0).abs() < 1e-4);
    assert!((rec_of(&table, parent).prev_r0[2] - 5.0).abs() < 1e-4);
    assert!((rec_of(&table, child).r0[2] - 18.0).abs() < 1e-4);
    assert!((rec_of(&table, child).prev_r0[2] - 8.0).abs() < 1e-4);

    // Toggle interpolation off on TestBody: motion history from the previous frame
    // settles to (15, 18) while r0 settles to authoritative (20, 23) (2 + 2 pushes,
    // coalesced by upload; static_entity untouched).
    table.clear_dirty_slots();
    world.get_component_mut::<TestBody>(parent).unwrap().0 = false;
    table.sync_cpu(&mut world, &mut atlases, &mut normals, true);
    assert_eq!(table.dirty_slot_count(), 4);
    assert!((rec_of(&table, parent).r0[2] - 20.0).abs() < 1e-4);
    assert!((rec_of(&table, parent).prev_r0[2] - 15.0).abs() < 1e-4);
    assert!((rec_of(&table, child).r0[2] - 23.0).abs() < 1e-4);
    assert!((rec_of(&table, child).prev_r0[2] - 18.0).abs() < 1e-4);

    // Next frame settles prev_r0 to (20, 23).
    table.clear_dirty_slots();
    table.sync_cpu(&mut world, &mut atlases, &mut normals, true);
    assert_eq!(table.dirty_slot_count(), 2);
    assert!((rec_of(&table, parent).prev_r0[2] - 20.0).abs() < 1e-4);
    assert!((rec_of(&table, child).prev_r0[2] - 23.0).abs() < 1e-4);

    // Subsequent overstep changes with zero interpolated slots touch zero slots.
    table.clear_dirty_slots();
    world.resource_mut::<FixedTimestep>().accumulator = 0.05;
    table.sync_cpu(&mut world, &mut atlases, &mut normals, true);
    assert_eq!(table.dirty_slot_count(), 0);
}

#[test]
fn visual_pose_2d_body_without_sprite_dirties_only_descendant_slot_and_settles_on_remove() {
    use acacia_ecs::engine::{PreviousPoseReader2D, PreviousPoseWatch2D, world_transform_2d};
    use acacia_ecs::{Added, Changed, Children, FixedTimestep, Parent, Transform2D};

    #[derive(Component, Clone, Copy)]
    struct TestBody(bool);

    #[derive(Component, Clone, Copy)]
    struct TestPrev(WorldTransform2D);

    fn read_prev(world: &World, entity: Entity) -> Option<WorldTransform2D> {
        let row = world.query_one::<(&TestBody, &TestPrev), Active, ()>(entity)?;
        let (body, prev) = row.get();
        body.0.then_some(prev.0)
    }

    fn poll_prev(world: &World, watch: &mut PreviousPoseWatch2D) -> bool {
        let mut any = false;
        world.query_each_tracked::<Entity, Active, Added<TestBody>>(&mut watch.driver_added, |_| any = true);
        world.query_each_tracked::<Entity, Active, Changed<TestBody>>(&mut watch.driver_changed, |_| any = true);
        world.query_each_tracked::<Entity, Active, Added<TestPrev>>(&mut watch.previous_added, |_| any = true);
        world.query_each_tracked::<Entity, Active, Changed<TestPrev>>(&mut watch.previous_changed, |_| any = true);
        any
    }

    let mut world = base_world();
    world.register_component::<Transform2D>("Transform2D");
    world.register_component::<TestBody>("TestBody");
    world.register_component::<TestPrev>("TestPrev");
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    PreviousPoseReader2D::register::<TestBody, TestPrev>(&mut world, read_prev, poll_prev);

    let tex = Some(GpuTextureId::from_parts(3, 1).unwrap());
    let sprite = make_sprite(AssetId::new(), tex, SpriteAlphaEncoding::Premultiplied);

    let mut fixed = FixedTimestep::with_fixed_delta(0.1);
    fixed.accumulator = 0.05; // alpha = 0.5
    world.insert_resource(fixed);

    for idx in 0..256 {
        let static_entity = world.spawn();
        world.add_component(
            static_entity,
            crate::engine::sprite_renderer_from_handle(sprite.clone()),
        );
        world.add_component(
            static_entity,
            world_transform_2d(Vec2::new(idx as f32, 0.0), 0.0, Vec2::ONE),
        );
    }

    let body = world.spawn();
    let prev = world_transform_2d(Vec2::new(0.0, 0.0), 0.0, Vec2::ONE);
    let curr = world_transform_2d(Vec2::new(40.0, 0.0), 0.0, Vec2::ONE);
    world.add_component(
        body,
        Transform2D::identity().with_local_position(Vector2::new(40.0, 0.0)),
    );
    world.add_component(body, curr);
    world.add_component(body, TestBody(true));
    world.add_component(body, TestPrev(prev));

    let child_sprite = world.spawn();
    let child_local = Transform2D::identity().with_local_position(Vector2::new(5.0, 0.0));
    world.add_component(child_sprite, crate::engine::sprite_renderer_from_handle(sprite));
    world.add_component(child_sprite, child_local);
    world.add_component(child_sprite, curr.combined_with_local(&child_local));
    world.set_parent(child_sprite, body);

    let mut table = SpriteGpuTable::new();
    let mut atlases = SpriteAtlasIndex::new();
    let mut normals = SpriteNormalIndex::new();

    let rec_of = |table: &SpriteGpuTable, e: Entity| -> GpuSpriteRecord {
        *table
            .records()
            .iter()
            .find(|r| r.entity_index == e.index() && r.entity_gen == e.generation())
            .expect("live sprite record for entity")
    };

    table.sync_cpu(&mut world, &mut atlases, &mut normals, true);
    assert_eq!(table.live_count(), 257);
    assert!((rec_of(&table, child_sprite).r0[2] - 25.0).abs() < 1e-4);

    table.clear_dirty_slots();
    world.resource_mut::<FixedTimestep>().accumulator = 0.025; // alpha = 0.25
    table.sync_cpu(&mut world, &mut atlases, &mut normals, true);
    assert_eq!(table.dirty_slot_count(), 1);
    assert!((rec_of(&table, child_sprite).r0[2] - 15.0).abs() < 1e-4);

    // Removing TestPrev from the sprite-less parent settles the child sprite even when alpha is unchanged.
    table.clear_dirty_slots();
    world.remove_component::<TestPrev>(body);
    table.sync_cpu(&mut world, &mut atlases, &mut normals, false);
    assert_eq!(table.dirty_slot_count(), 1);
    assert!((rec_of(&table, child_sprite).r0[2] - 45.0).abs() < 1e-4);
}

#[test]
fn reloaded_sprite_and_atlas_asset_events_rebuild_only_referencing_slots_at_rest() {
    use crate::instance::pack_region_uv;
    use acacia_loader::AssetEvent;

    let mut world = base_world();
    world.register_event::<AssetEvent>();

    let [atlas_a_id, atlas_b_id] = sorted_asset_ids::<2>();
    let tex_a = GpuTextureId::from_parts(1, 1).unwrap();
    let tex_b = GpuTextureId::from_parts(2, 1).unwrap();
    let atlas_a = loaded(
        atlas_a_id,
        TextureAtlas {
            gpu_texture: Some(tex_a),
            width: 64,
            height: 64,
            alpha_mode: SpriteAlphaEncoding::Premultiplied,
            ..Default::default()
        },
    );
    let atlas_b = loaded(
        atlas_b_id,
        TextureAtlas {
            gpu_texture: Some(tex_b),
            width: 64,
            height: 64,
            alpha_mode: SpriteAlphaEncoding::Premultiplied,
            ..Default::default()
        },
    );
    let sprite_a = loaded(
        AssetId::new(),
        crate::engine::sprite_from_atlas(
            atlas_a.clone(),
            Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)),
            Vec2::splat(0.5),
            1.0,
        ),
    );
    let sprite_b = loaded(
        AssetId::new(),
        crate::engine::sprite_from_atlas(
            atlas_b,
            Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)),
            Vec2::splat(0.5),
            1.0,
        ),
    );

    let reloaded_entity = world.spawn();
    world.add_component(
        reloaded_entity,
        crate::engine::sprite_renderer_from_handle(sprite_a.clone()),
    );
    world.add_component(reloaded_entity, WorldTransform2D::default());

    let untouched_entity = world.spawn();
    world.add_component(untouched_entity, crate::engine::sprite_renderer_from_handle(sprite_b));
    world.add_component(untouched_entity, WorldTransform2D::default());

    let mut table = SpriteGpuTable::new();
    let mut atlases = SpriteAtlasIndex::new();
    let mut normals = SpriteNormalIndex::new();
    table.sync_cpu(&mut world, &mut atlases, &mut normals, true);
    table.clear_dirty_slots();
    table.sync_cpu(&mut world, &mut atlases, &mut normals, true);
    assert_eq!(table.dirty_slot_count(), 0);

    let slot_a = *table.entity_to_slot.get(&reloaded_entity).unwrap() as usize;
    let slot_b = *table.entity_to_slot.get(&untouched_entity).unwrap() as usize;
    let untouched_before = table.records()[slot_b];

    // Reload sprite_a with a new region while both entities stay at rest (no component write).
    acacia_loader::engine::handle_reload_with(
        &sprite_a,
        crate::engine::sprite_from_atlas(
            atlas_a.clone(),
            Rect::from_min_max(Vector2::splat(16.0), Vector2::splat(48.0)),
            Vec2::splat(0.5),
            1.0,
        ),
    );
    world.send_event(AssetEvent::Reloaded { id: sprite_a.id() });
    world.swap_events();
    table.sync_cpu(&mut world, &mut atlases, &mut normals, true);

    let expected_uv = pack_region_uv(0.25, 0.25, 0.75, 0.75);
    let expected_uv_lo = u32::from(expected_uv[0]) | (u32::from(expected_uv[1]) << 16);
    let expected_uv_hi = u32::from(expected_uv[2]) | (u32::from(expected_uv[3]) << 16);
    assert_eq!(
        table.records()[slot_a].region_uv_lo,
        expected_uv_lo,
        "reloaded Sprite asset event must rebuild the referencing slot's UV region"
    );
    assert_eq!(table.records()[slot_a].region_uv_hi, expected_uv_hi);
    assert_eq!(table.records()[slot_a].r0, [32.0, 0.0, 0.0]);
    assert_eq!(
        table.dirty_slot_count(),
        1,
        "only the reloaded sprite's slot must be marked dirty"
    );
    assert_eq!(table.records()[slot_b], untouched_before);

    // Settle motion history from the sprite resize so both sprites are at rest again.
    world.swap_events();
    table.sync_cpu(&mut world, &mut atlases, &mut normals, true);
    table.clear_dirty_slots();
    table.sync_cpu(&mut world, &mut atlases, &mut normals, true);
    assert_eq!(table.dirty_slot_count(), 0);

    // Reload atlas_a with doubled dimensions (128x128) and verify region_uv rescales without component edits.
    acacia_loader::engine::handle_reload_with(
        &atlas_a,
        TextureAtlas {
            gpu_texture: Some(tex_a),
            width: 128,
            height: 128,
            alpha_mode: SpriteAlphaEncoding::Premultiplied,
            ..Default::default()
        },
    );
    world.send_event(AssetEvent::Reloaded { id: atlas_a_id });
    world.swap_events();
    table.sync_cpu(&mut world, &mut atlases, &mut normals, true);

    let rescaled_uv = pack_region_uv(0.125, 0.125, 0.375, 0.375);
    let rescaled_uv_lo = u32::from(rescaled_uv[0]) | (u32::from(rescaled_uv[1]) << 16);
    assert_eq!(table.records()[slot_a].region_uv_lo, rescaled_uv_lo);
    assert_eq!(table.dirty_slot_count(), 1);
    assert_eq!(table.records()[slot_b], untouched_before);
}

#[test]
fn per_renderer_filter_override_survives_atlas_metadata_refresh() {
    let mut world = base_world();
    let [atlas_id] = sorted_asset_ids::<1>();
    let tex = GpuTextureId::from_parts(9, 1).unwrap();
    let atlas = loaded(
        atlas_id,
        TextureAtlas {
            gpu_texture: Some(tex),
            width: 16,
            height: 16,
            filter_mode: FilterMode::Linear,
            alpha_mode: SpriteAlphaEncoding::Straight,
            ..Default::default()
        },
    );
    let sprite = loaded(
        AssetId::new(),
        crate::engine::sprite_from_atlas(
            atlas,
            Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)),
            Vec2::splat(0.5),
            1.0,
        ),
    );

    let inherit_e = world.spawn();
    world.add_component(
        inherit_e,
        crate::engine::sprite_renderer_from_handle(sprite.clone()).with_filter_mode(None),
    );
    world.add_component(inherit_e, WorldTransform2D::default());

    let override_e = world.spawn();
    world.add_component(
        override_e,
        crate::engine::sprite_renderer_from_handle(sprite).with_filter_mode(Some(FilterMode::Nearest)),
    );
    world.add_component(override_e, WorldTransform2D::default());

    let mut table = SpriteGpuTable::new();
    let mut atlases = SpriteAtlasIndex::new();
    let mut normals = SpriteNormalIndex::new();
    table.sync_cpu(&mut world, &mut atlases, &mut normals, true);

    let slot_inherit = *table.entity_to_slot.get(&inherit_e).unwrap() as usize;
    let slot_override = *table.entity_to_slot.get(&override_e).unwrap() as usize;
    assert_ne!(table.records()[slot_inherit].sort_meta & (1 << FILTER_LINEAR_BIT), 0);
    assert_eq!(table.records()[slot_override].sort_meta & (1 << FILTER_LINEAR_BIT), 0);
    // Mixed Nearest + Linear in mask 1 requires non-bindless fallback (`None`).
    assert_eq!(table.uniform_filter_mode_for_mask(1), None);

    // Refresh atlas metadata to Nearest: both slots become Nearest.
    atlases.register(atlas_id, Some(tex), SpriteAlphaEncoding::Straight, FilterMode::Nearest);
    table.sync_cpu(&mut world, &mut atlases, &mut normals, true);
    assert_eq!(table.records()[slot_inherit].sort_meta & (1 << FILTER_LINEAR_BIT), 0);
    assert_eq!(table.records()[slot_override].sort_meta & (1 << FILTER_LINEAR_BIT), 0);
    assert_eq!(table.uniform_filter_mode_for_mask(1), Some(FilterMode::Nearest));

    // Refresh atlas metadata back to Linear: Atlas-mode slot flips to Linear, Nearest override stays Nearest!
    atlases.register(atlas_id, Some(tex), SpriteAlphaEncoding::Straight, FilterMode::Linear);
    table.sync_cpu(&mut world, &mut atlases, &mut normals, true);
    assert_ne!(table.records()[slot_inherit].sort_meta & (1 << FILTER_LINEAR_BIT), 0);
    assert_eq!(table.records()[slot_override].sort_meta & (1 << FILTER_LINEAR_BIT), 0);
    assert_eq!(table.uniform_filter_mode_for_mask(1), None);
}

#[test]
fn sliced_zero_size_and_polygon_mode_manage_slots_and_polygon_records() {
    use crate::renderer::SpriteDrawMode;
    use crate::sprite_asset::SpriteMesh;

    let mut world = base_world();
    let [atlas_id] = sorted_asset_ids::<1>();
    let tex = GpuTextureId::from_parts(11, 1).unwrap();
    let atlas = loaded(
        atlas_id,
        TextureAtlas {
            gpu_texture: Some(tex),
            width: 16,
            height: 16,
            alpha_mode: SpriteAlphaEncoding::Straight,
            ..Default::default()
        },
    );
    let mut inner = crate::engine::sprite_from_atlas(
        atlas,
        Rect::from_min_max(Vector2::ZERO, Vector2::splat(8.0)),
        Vec2::splat(0.5),
        1.0,
    );
    inner.border = Some(Vector4::new(2.0, 2.0, 2.0, 2.0));
    inner.mesh = Some(SpriteMesh {
        vertices: vec![Vec2::new(0.0, 0.0), Vec2::new(8.0, 0.0), Vec2::new(0.0, 8.0)],
        uvs: vec![Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0)],
        indices: vec![0, 1, 2],
    });
    let sprite = loaded(AssetId::new(), inner);

    let e = world.spawn();
    world.add_component(
        e,
        crate::engine::sprite_renderer_from_handle(sprite)
            .with_draw_mode(SpriteDrawMode::Sliced)
            .with_size(Vector2::new(12.0, 10.0))
            .unwrap(),
    );
    world.add_component(e, WorldTransform2D::default());

    let mut table = SpriteGpuTable::new();
    let mut atlases = SpriteAtlasIndex::new();
    let mut normals = SpriteNormalIndex::new();
    table.sync_cpu(&mut world, &mut atlases, &mut normals, true);
    assert_eq!(table.quad_live_count_for_mask(1), 9);
    assert_eq!(table.polygon_live_count_for_mask(1), 0);
    assert_eq!(table.extra_slot_count(e), 8);

    // Zero size emits 0 visible quads and reclaims extra slots.
    world
        .get_component_mut::<SpriteRenderer>(e)
        .unwrap()
        .set_size(Vector2::new(0.0, 10.0))
        .unwrap();
    table.sync_cpu(&mut world, &mut atlases, &mut normals, true);
    assert_eq!(table.quad_live_count_for_mask(1), 0);
    assert_eq!(table.extra_slot_count(e), 0);
    assert_eq!(table.free_slot_count(), 8);

    // Switching to Simple activates the polygon mesh record with 0 live quad slots.
    world
        .get_component_mut::<SpriteRenderer>(e)
        .unwrap()
        .set_draw_mode(SpriteDrawMode::Simple);
    table.sync_cpu(&mut world, &mut atlases, &mut normals, true);
    assert_eq!(table.quad_live_count_for_mask(1), 0);
    assert_eq!(table.polygon_live_count_for_mask(1), 1);
    assert_eq!(table.live_count_for_mask(1), 1);
}
