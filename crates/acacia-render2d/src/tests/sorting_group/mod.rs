use super::*;
use acacia_app::{SortLayer, SortOrder};
use acacia_core::{AssetId, CompareFunction, Rect, Vector2};
use acacia_ecs::{Disabled, Parent, Transform2D, World, WorldTransform2D};
use acacia_gpu::GpuTextureId;
use acacia_loader::Handle;
use acacia_rhi::StencilOperation;
use std::sync::Arc;

use crate::atlas_index::{SpriteAtlasIndex, SpriteNormalIndex};
use crate::camera2d::{Camera2D, ScreenSize};
use crate::gpu_cull::NonSpriteDrawKind;
use crate::gpu_table::SpriteGpuTable;
use crate::pipeline::{SPRITE_STENCIL_FORMAT, sprite_stencil_depth_state};
use crate::render_feature::cull_pass::collect_non_sprite_draws;
use crate::render_feature::{RenderDraw2D, RenderDrawContributor2D, RenderPassTarget2D, collect_sprites};
use crate::sort::{IsometricProjection, IsometricSort, YSort, sprite_sort_key};
use crate::sprite_asset::{Sprite, SpriteAlphaEncoding, TextureAtlas};
use crate::sprite_mask::{
    SpriteMask, SpriteMaskError, SpriteMaskInteraction, encode_mask_alpha_cutoff, mask_custom_range_boundaries,
};

fn test_world() -> World {
    let mut world = World::new();
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<SpriteRenderer>("SpriteRenderer");
    world.register_component::<SortingGroup>("SortingGroup");
    world.register_component::<SpriteMask>("SpriteMask");
    world.register_component::<Parent>("Parent");
    world.register_component::<YSort>("YSort");
    world.register_component::<IsometricSort>("IsometricSort");
    world.register_component::<Disabled>("Disabled");
    world.register_component::<Camera2D>("Camera2D");
    world
}

fn make_loaded_sprite(atlas_id: AssetId) -> (Handle<TextureAtlas>, Handle<Sprite>) {
    let atlas = Handle::from_loaded(
        atlas_id,
        Arc::new(TextureAtlas {
            gpu_texture: Some(GpuTextureId::PLACEHOLDER),
            width: 16,
            height: 16,
            alpha_mode: SpriteAlphaEncoding::Straight,
            ..Default::default()
        }),
    );
    let sprite = Handle::from_loaded(
        AssetId::new(),
        Arc::new(crate::engine::sprite_from_atlas(
            atlas.clone(),
            Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)),
            Vec2::splat(0.5),
            16.0,
        )),
    );
    (atlas, sprite)
}

#[test]
fn sorting_group_accessors_and_builders() {
    let mut group = SortingGroup::default();
    assert_eq!(group.sort_layer(), SortLayer::new(0));
    assert_eq!(group.sort_order(), SortOrder::new(0));

    group.set_sort_layer(SortLayer::new(7));
    group.set_sort_order(SortOrder::new(-12));
    assert_eq!(group.sort_layer(), SortLayer::new(7));
    assert_eq!(group.sort_order(), SortOrder::new(-12));

    let built = SortingGroup::new()
        .with_sort_layer(SortLayer::new(3))
        .with_sort_order(SortOrder::new(42));
    assert_eq!(built.sort_layer(), SortLayer::new(3));
    assert_eq!(built.sort_order(), SortOrder::new(42));
}

#[test]
fn world_has_sorting_groups_tracks_presence_and_parent_cycles_terminate() {
    let mut world = test_world();
    assert!(!world_has_sorting_groups(&world));

    let a = world.spawn();
    let b = world.spawn();
    world.add_component(a, SortingGroup::new().with_sort_order(SortOrder::new(1)));
    assert!(world_has_sorting_groups(&world));

    // Introduce a parent cycle A -> B -> A and ensure chain & root lookup terminate.
    world.add_component(a, Parent(b));
    world.add_component(b, Parent(a));
    let chain = active_sorting_group_chain(&world, a);
    assert!(!chain.is_empty());
    assert!(chain.len() <= MAX_SORTING_GROUP_DEPTH);
    assert!(root_sorting_group_for(&world, a).is_some());

    // Disabling the SortingGroup component excludes it from the active chain.
    world.set_component_enabled::<SortingGroup>(a, false);
    assert!(active_sorting_group_chain(&world, a).is_empty());
    assert!(root_sorting_group_for(&world, a).is_none());

    // Re-enabling then adding Disabled excludes it as well.
    world.set_component_enabled::<SortingGroup>(a, true);
    assert_eq!(root_sorting_group_for(&world, a).map(|(e, _)| e), Some(a));
    world.add_component(a, Disabled);
    assert!(active_sorting_group_chain(&world, a).is_empty());

    world.remove_component::<SortingGroup>(a);
    assert!(!world_has_sorting_groups(&world));
}

#[test]
fn sprite_sort_key_and_collect_sprites_respect_nested_and_tied_sorting_groups() {
    let mut world = test_world();
    world.insert_resource(ScreenSize::new(64, 64));
    let cam = world.spawn();
    world.add_component(cam, Camera2D::default());
    world.add_component(cam, Transform2D::identity().to_world());

    let (atlas_a, sprite_a) = make_loaded_sprite(AssetId::new());
    let (_atlas_b, sprite_b) = make_loaded_sprite(AssetId::new());

    let bg = world.spawn();
    world.add_component(
        bg,
        crate::engine::sprite_renderer_from_handle(sprite_a.clone()).with_sort_order(SortOrder::new(4)),
    );
    world.add_component(bg, Transform2D::identity().to_world());

    let fg = world.spawn();
    world.add_component(
        fg,
        crate::engine::sprite_renderer_from_handle(sprite_a.clone()).with_sort_order(SortOrder::new(6)),
    );
    world.add_component(fg, Transform2D::identity().to_world());

    // Two distinct groups tying at (layer 0, order 5, depth 0).
    let g0 = world.spawn();
    world.add_component(g0, SortingGroup::new().with_sort_order(SortOrder::new(5)));
    world.add_component(g0, Transform2D::identity().to_world());

    let g1 = world.spawn();
    world.add_component(g1, SortingGroup::new().with_sort_order(SortOrder::new(5)));
    world.add_component(g1, Transform2D::identity().to_world());

    // Nested sub-group inside g0 at order 2.
    let sub = world.spawn();
    world.add_component(sub, Parent(g0));
    world.add_component(sub, SortingGroup::new().with_sort_order(SortOrder::new(2)));
    world.add_component(sub, Transform2D::identity().to_world());

    // Child inside nested sub-group has order 50, yet sorts BEFORE g0's direct child at order 10.
    let sub_child = world.spawn();
    world.add_component(sub_child, Parent(sub));
    world.add_component(
        sub_child,
        crate::engine::sprite_renderer_from_handle(sprite_b.clone()).with_sort_order(SortOrder::new(50)),
    );
    world.add_component(sub_child, Transform2D::identity().to_world());

    let g0_high = world.spawn();
    world.add_component(g0_high, Parent(g0));
    world.add_component(
        g0_high,
        crate::engine::sprite_renderer_from_handle(sprite_a.clone()).with_sort_order(SortOrder::new(10)),
    );
    world.add_component(g0_high, Transform2D::identity().to_world());

    // Child in g1 has lower order (-100) than g0's children, yet all of g1 draws after g0.
    let g1_low = world.spawn();
    world.add_component(g1_low, Parent(g1));
    world.add_component(
        g1_low,
        crate::engine::sprite_renderer_from_handle(sprite_b).with_sort_order(SortOrder::new(-100)),
    );
    world.add_component(g1_low, Transform2D::identity().to_world());

    let frame = collect_sprites(&world);
    let entities: Vec<Entity> = frame.sprites.iter().map(|s| s.entity).collect();
    assert_eq!(entities, vec![bg, sub_child, g0_high, g1_low, fg]);

    // sprite_sort_key agrees with collect_sprites ordering.
    let atlas_ref = atlas_a.get().unwrap();
    let key = |e: Entity| {
        let r = world.get_component::<SpriteRenderer>(e).unwrap();
        let tx = world.get_component::<WorldTransform2D>(e).unwrap();
        sprite_sort_key(&world, e, &r, tx.position().to_glam(), &atlas_ref, 0)
    };
    assert!(key(bg) < key(sub_child));
    assert!(key(sub_child) < key(g0_high));
    assert!(key(g0_high) < key(g1_low));
    assert!(key(g1_low) < key(fg));
}

#[test]
fn sorting_group_ysort_and_isometric_sort_order_groups_by_root_position() {
    let mut world = test_world();
    world.insert_resource(IsometricProjection::default());
    let (atlas, sprite) = make_loaded_sprite(AssetId::new());
    let atlas_ref = atlas.get().unwrap();

    let upper_group = world.spawn();
    world.add_component(upper_group, SortingGroup::new());
    world.add_component(upper_group, YSort);
    world.add_component(
        upper_group,
        Transform2D::identity()
            .with_local_position(Vector2::new(0.0, 10.0))
            .to_world(),
    );

    let lower_group = world.spawn();
    world.add_component(lower_group, SortingGroup::new());
    world.add_component(lower_group, YSort);
    world.add_component(
        lower_group,
        Transform2D::identity()
            .with_local_position(Vector2::new(0.0, -5.0))
            .to_world(),
    );

    let child_upper = world.spawn();
    world.add_component(child_upper, Parent(upper_group));
    world.add_component(child_upper, crate::engine::sprite_renderer_from_handle(sprite.clone()));
    world.add_component(
        child_upper,
        Transform2D::identity()
            .with_local_position(Vector2::new(0.0, -100.0))
            .to_world(),
    );

    let child_lower = world.spawn();
    world.add_component(child_lower, Parent(lower_group));
    world.add_component(child_lower, crate::engine::sprite_renderer_from_handle(sprite));
    world.add_component(
        child_lower,
        Transform2D::identity()
            .with_local_position(Vector2::new(0.0, 100.0))
            .to_world(),
    );

    let key_upper = sprite_sort_key(
        &world,
        child_upper,
        &world.get_component::<SpriteRenderer>(child_upper).unwrap(),
        Vec2::new(0.0, -100.0),
        &atlas_ref,
        0,
    );
    let key_lower = sprite_sort_key(
        &world,
        child_lower,
        &world.get_component::<SpriteRenderer>(child_lower).unwrap(),
        Vec2::new(0.0, 100.0),
        &atlas_ref,
        0,
    );
    // Lower Y (-5.0) draws in front of higher Y (+10.0) under +Y up.
    assert!(key_upper < key_lower);
}

#[test]
fn sprite_mask_validation_stencil_state_and_custom_range_boundaries() {
    let sprite = Handle::<Sprite>::new(AssetId::new());
    let mut mask = crate::engine::sprite_mask_from_handle(sprite.clone());
    assert_eq!(mask.alpha_cutoff(), 0.5);
    assert!(!mask.is_custom_range_active());
    assert_eq!(mask.front_sort_layer(), SortLayer::new(0));
    assert_eq!(mask.front_sort_order(), SortOrder::new(0));
    assert_eq!(mask.back_sort_layer(), SortLayer::new(0));
    assert_eq!(mask.back_sort_order(), SortOrder::new(0));

    for valid in [0.0_f32, 0.25, 0.5, 1.0] {
        assert_eq!(mask.set_alpha_cutoff(valid), Ok(()));
        assert_eq!(mask.alpha_cutoff(), valid);
    }
    for invalid in [-0.001_f32, 1.001, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert_eq!(
            mask.set_alpha_cutoff(invalid),
            Err(SpriteMaskError::AlphaCutoffOutOfRange)
        );
        assert_eq!(mask.alpha_cutoff(), 1.0);
    }
    assert!(matches!(
        crate::engine::sprite_mask_from_handle(sprite).with_alpha_cutoff(1.5),
        Err(SpriteMaskError::AlphaCutoffOutOfRange)
    ));

    // MaskInteraction conversions.
    for (interaction, name, raw) in [
        (SpriteMaskInteraction::None, "None", 0u8),
        (SpriteMaskInteraction::VisibleInsideMask, "VisibleInsideMask", 1u8),
        (SpriteMaskInteraction::VisibleOutsideMask, "VisibleOutsideMask", 2u8),
    ] {
        assert_eq!(interaction.as_str(), name);
        assert_eq!(SpriteMaskInteraction::from_name(name), Some(interaction));
        assert_eq!(crate::engine::sprite_mask_interaction_to_u8(interaction), raw);
        assert_eq!(crate::engine::sprite_mask_interaction_from_u8(raw), Some(interaction));
    }
    assert_eq!(SpriteMaskInteraction::from_name("Unknown"), None);
    assert_eq!(crate::engine::sprite_mask_interaction_from_u8(3), None);

    // Stencil depth state helper.
    assert!(sprite_stencil_depth_state(None, SpriteMaskInteraction::VisibleInsideMask).is_none());
    for (interaction, expected_cmp) in [
        (SpriteMaskInteraction::None, CompareFunction::Always),
        (SpriteMaskInteraction::VisibleInsideMask, CompareFunction::NotEqual),
        (SpriteMaskInteraction::VisibleOutsideMask, CompareFunction::Equal),
    ] {
        let ds = sprite_stencil_depth_state(Some(SPRITE_STENCIL_FORMAT), interaction).unwrap();
        assert_eq!(ds.format, SPRITE_STENCIL_FORMAT);
        assert_eq!(ds.depth_write_enabled, Some(false));
        assert_eq!(ds.depth_compare, Some(CompareFunction::Always));
        assert_eq!(ds.stencil.read_mask, 0xff);
        assert_eq!(ds.stencil.write_mask, 0x00);
        assert_eq!(ds.stencil.front.compare, expected_cmp);
        assert_eq!(ds.stencil.back.compare, expected_cmp);
        assert_eq!(ds.stencil.front.pass_op, StencilOperation::Keep);
    }

    // 16-bit cutoff encoding round-trips cleanly.
    for cutoff in [0.0_f32, 0.25, 0.5, 0.75, 1.0] {
        let encoded = encode_mask_alpha_cutoff(cutoff);
        let decoded = (f32::from(encoded[0]) / 255.0) + (f32::from(encoded[1]) / 65025.0);
        assert!((decoded - cutoff).abs() < 1e-4, "cutoff={cutoff} decoded={decoded}");
    }

    // Empty custom range (back > front) emits None; valid range brackets sprites in [back..=front].
    assert_eq!(
        mask_custom_range_boundaries(
            SortLayer::new(1),
            SortOrder::new(0),
            SortLayer::new(0),
            SortOrder::new(5)
        ),
        None
    );
    assert_eq!(
        mask_custom_range_boundaries(
            SortLayer::new(0),
            SortOrder::new(5),
            SortLayer::new(0),
            SortOrder::new(4)
        ),
        None
    );
    let (inc, dec) = mask_custom_range_boundaries(
        SortLayer::new(0),
        SortOrder::new(1),
        SortLayer::new(0),
        SortOrder::new(2),
    )
    .expect("valid range");
    assert!(inc < dec);
}

#[test]
fn sprite_gpu_table_tracks_sorting_group_enablement_and_removal() {
    let mut world = test_world();
    let (atlas, sprite) = make_loaded_sprite(AssetId::new());
    let mut atlas_index = SpriteAtlasIndex::default();
    atlas_index.register(
        atlas.id(),
        Some(GpuTextureId::PLACEHOLDER),
        SpriteAlphaEncoding::Straight,
        acacia_core::FilterMode::Nearest,
    );
    let mut normal_index = SpriteNormalIndex::default();
    let mut table = SpriteGpuTable::new();

    let group = world.spawn();
    world.add_component(group, SortingGroup::new().with_sort_order(SortOrder::new(5)));
    world.add_component(group, Transform2D::identity().to_world());

    let child = world.spawn();
    world.add_component(child, Parent(group));
    world.add_component(
        child,
        crate::engine::sprite_renderer_from_handle(sprite).with_sort_order(SortOrder::new(100)),
    );
    world.add_component(child, Transform2D::identity().to_world());

    table.sync_cpu(&mut world, &mut atlas_index, &mut normal_index, false);
    assert!(table.sorting_group_index().is_some());
    assert_eq!(table.records().len(), 1);
    assert_ne!(
        table.records()[0].sort_meta & crate::gpu_table::FLAG_IN_SORTING_GROUP,
        0
    );

    // Disable SortingGroup -> sprite drops back to ungrouped.
    world.set_component_enabled::<SortingGroup>(group, false);
    table.sync_cpu(&mut world, &mut atlas_index, &mut normal_index, false);
    assert!(table.sorting_group_index().is_none());
    assert_eq!(
        table.records()[0].sort_meta & crate::gpu_table::FLAG_IN_SORTING_GROUP,
        0
    );

    // Re-enable -> sprite rejoins group.
    world.set_component_enabled::<SortingGroup>(group, true);
    table.sync_cpu(&mut world, &mut atlas_index, &mut normal_index, false);
    assert!(table.sorting_group_index().is_some());
    assert_ne!(
        table.records()[0].sort_meta & crate::gpu_table::FLAG_IN_SORTING_GROUP,
        0
    );

    // Remove SortingGroup -> fast path resumes.
    world.remove_component::<SortingGroup>(group);
    table.sync_cpu(&mut world, &mut atlas_index, &mut normal_index, false);
    assert!(table.sorting_group_index().is_none());
    assert_eq!(
        table.records()[0].sort_meta & crate::gpu_table::FLAG_IN_SORTING_GROUP,
        0
    );
}

struct ContributedDraws(Vec<RenderDraw2D>);

impl acacia_ecs::Resource for ContributedDraws {}

fn collect_contributed_draws(world: &World, output: &mut Vec<RenderDraw2D>) {
    output.extend(world.resource::<ContributedDraws>().0.iter().copied());
}

fn submit_nothing(
    _world: &World,
    _pass: &mut acacia_gpu::api::RenderPass<'_>,
    _gpu: &acacia_gpu::GpuDevice,
    _textures: &acacia_gpu::TextureStore,
    _item_index: usize,
    _target: RenderPassTarget2D,
) {
}

fn spawn_group(world: &mut World, parent: Option<Entity>, order: i16) -> Entity {
    let group = world.spawn();
    world.add_component(group, SortingGroup::new().with_sort_order(SortOrder::new(order)));
    world.add_component(group, Transform2D::identity().to_world());
    if let Some(parent) = parent {
        world.add_component(group, Parent(parent));
    }
    group
}

fn spawn_child_sprite(world: &mut World, parent: Entity, sprite: &Handle<Sprite>, order: i16) -> Entity {
    let child = world.spawn();
    world.add_component(child, Parent(parent));
    world.add_component(
        child,
        crate::engine::sprite_renderer_from_handle(sprite.clone()).with_sort_order(SortOrder::new(order)),
    );
    world.add_component(child, Transform2D::identity().to_world());
    child
}

fn contributed_key(order: i16) -> u128 {
    acacia_render::sort_key::encode(SortLayer::new(0), true, SortOrder::new(order), 0.0, 0, 0)
}

#[test]
fn contributed_draws_sort_among_the_sprites_of_their_group() {
    let mut world = test_world();
    let (atlas, sprite) = make_loaded_sprite(AssetId::new());
    let mut atlas_index = SpriteAtlasIndex::default();
    atlas_index.register(
        atlas.id(),
        Some(GpuTextureId::PLACEHOLDER),
        SpriteAlphaEncoding::Straight,
        acacia_core::FilterMode::Nearest,
    );

    let group = spawn_group(&mut world, None, 5);
    let nested = spawn_group(&mut world, Some(group), 5);
    let without_sprites = spawn_group(&mut world, None, 7);
    let low = spawn_child_sprite(&mut world, group, &sprite, 0);
    let inner = spawn_child_sprite(&mut world, nested, &sprite, 100);
    let high = spawn_child_sprite(&mut world, group, &sprite, 10);

    let mut draws = Vec::new();
    let mut contributed = Vec::new();
    for (parent, order) in [
        (Some(group), 20),
        (Some(group), 3),
        (Some(group), 2),
        (Some(nested), 200),
        (Some(without_sprites), 0),
        (None, 5),
        (None, 6),
    ] {
        let entity = world.spawn();
        if let Some(parent) = parent {
            world.add_component(entity, Parent(parent));
        }
        draws.push(RenderDraw2D::new(contributed_key(order), draws.len()).with_entity(entity));
        contributed.push((entity, contributed_key(order)));
    }
    let mut registry = RenderDrawRegistry2D::new();
    registry.register(RenderDrawContributor2D::new(
        "test::draws",
        collect_contributed_draws,
        submit_nothing,
    ));
    world.insert_resource(registry);
    world.insert_resource(ContributedDraws(draws));

    let mut table = SpriteGpuTable::new();
    table.sync_cpu(&mut world, &mut atlas_index, &mut SpriteNormalIndex::default(), false);
    let mut sprite_ranks: Vec<u32> = table.records().iter().map(|record| record.entity_index).collect();
    sprite_ranks.sort_unstable();
    assert_eq!(sprite_ranks, [1, 2, 3], "low, inner and high in painter order");

    let ordered = collect_non_sprite_draws(&world, Some(&table), true, &[], &[], &[], &[], &[], &[]);
    let placed: Vec<(usize, u32)> = ordered
        .iter()
        .map(|draw| match draw.kind {
            NonSpriteDrawKind::Contributor { item_index, .. } => (item_index, draw.boundary_key[3]),
            _ => panic!("only contributed draws exist"),
        })
        .collect();
    // A draw paints before the sprite of the rank it carries: 2 and 3 before
    // `inner`, the nested one before `high`, and 20 after the last sprite.
    assert_eq!(placed, [(5, 0), (2, 2), (1, 2), (3, 3), (0, 4), (6, 0), (4, 1)]);

    let atlas_ref = atlas.get().unwrap();
    let sprite_key = |entity: Entity| {
        let renderer = world.get_component::<SpriteRenderer>(entity).unwrap();
        sprite_sort_key(&world, entity, &renderer, Vec2::ZERO, &atlas_ref, 0)
    };
    let draw_key = |index: usize| {
        let (entity, key) = contributed[index];
        contributed_sort_key(&world, entity, key)
    };
    let picked = [
        draw_key(5),
        sprite_key(low),
        draw_key(2),
        draw_key(1),
        sprite_key(inner),
        draw_key(3),
        sprite_key(high),
        draw_key(0),
        draw_key(6),
        draw_key(4),
    ];
    assert!(picked.is_sorted_by(|a, b| a < b), "picking orders hits as painted");
}

#[test]
fn a_group_lights_what_it_holds_on_the_layer_of_its_root() {
    let mut world = test_world();
    let own = SortLayer::new(1);
    let entity = world.spawn();
    assert_eq!(effective_sort_layer(&world, entity, own), own);

    let root = spawn_group(&mut world, None, 0);
    world
        .get_component_mut::<SortingGroup>(root)
        .unwrap()
        .set_sort_layer(SortLayer::new(5));
    let nested = spawn_group(&mut world, Some(root), 0);
    assert_eq!(effective_sort_layer(&world, entity, own), own);

    world.add_component(entity, Parent(nested));
    assert_eq!(effective_sort_layer(&world, entity, own), SortLayer::new(5));
}
