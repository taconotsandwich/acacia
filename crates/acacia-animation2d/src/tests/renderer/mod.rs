use std::collections::HashMap;

use acacia_api_desc::{ComponentDimension, RoleScope};
use acacia_app::{App, MinimalPlugins, SortLayer, SortOrder};
use acacia_core::{Asset, AssetId, Color, Entity, NodePose2D, Rect, SkinInfluence, SkinInfluences};
use acacia_ecs::change_detection::ChangeReader;
use acacia_ecs::{Active, Changed, Transform2D, World, WorldTransform2D};
use acacia_loader::Handle;
use acacia_node::{NodeComponent, NodeComponentRegistry};
use acacia_render::sort_key::{decode_layer, decode_order};
use acacia_render2d::{
    RenderDrawRegistry2D, RenderPassTarget2D, Sprite, SpriteTargetSpace, TextureAtlas, sprite_sort_key,
};
use acacia_rhi::{BlendFactor, TextureFormat};
use glam::Vec2;
use uuid::Uuid;

use crate::AnimationPlugin2D;
use crate::renderer::{
    SKELETON2D_DRAW_CONTRIBUTOR_ID, SkeletonPreparedFrame2D, SkeletonRenderPlugin2D, SkeletonRenderer,
    SkeletonRendererError, SkeletonShadowCaster, SlotTintOverride2D, blend_state_for_slot_mode, compute_convex_hull_2d,
    prepare_skeleton_frame_2d, skeleton_shader_defines,
};
use crate::skeletal_animator::Animator2D;
use crate::skeleton::{
    Attachment2D, BoneData2D, BoneInheritMode, BonePose2D, BoundingBoxAttachment2D, ClippingAttachment2D,
    MeshAttachment2D, RegionAttachment2D, ResolvedAttachment2D, SKELETON2D_FORMAT_VERSION, Skeleton2D, SlotBlendMode,
    SlotData2D, StoredSkeleton2D, StoredSkin2D, StoredSkinEntry2D, VertexVertices2D,
};

fn loaded_handle<T: Asset>(id: AssetId, value: T) -> Handle<T> {
    let handle = Handle::<T>::new(id);
    assert!(acacia_loader::engine::handle_set_loading(&handle));
    assert!(acacia_loader::engine::handle_set_loaded(&handle, value));
    handle
}

fn make_loaded_sprite(id_u128: u128, atlas_id_u128: u128, rect: Rect) -> (AssetId, Sprite) {
    let atlas = acacia_render2d::engine::texture_atlas_from_data(acacia_render2d::engine::TextureAtlasData {
        width: 256,
        height: 128,
        ..Default::default()
    });
    let atlas_handle = loaded_handle(AssetId::from_uuid(Uuid::from_u128(atlas_id_u128)), atlas);
    let sprite = Sprite::from_atlas(atlas_handle, rect, Vec2::splat(0.5), 100.0);
    (AssetId::from_uuid(Uuid::from_u128(id_u128)), sprite)
}

fn hydrate_skeleton_sprites(skel: &Skeleton2D, sprites: &HashMap<AssetId, Sprite>) {
    for entry in skel.default_skin().entries() {
        match &entry.attachment {
            ResolvedAttachment2D::Region {
                sprite,
                sequence_frames,
                ..
            }
            | ResolvedAttachment2D::Mesh {
                sprite,
                sequence_frames,
                ..
            } => {
                if sprite.get().is_none()
                    && let Some(data) = sprites.get(&sprite.id())
                {
                    let _ = acacia_loader::engine::handle_set_loading(sprite);
                    let _ = acacia_loader::engine::handle_set_loaded(sprite, data.clone());
                }
                for frame in sequence_frames {
                    if frame.get().is_none()
                        && let Some(data) = sprites.get(&frame.id())
                    {
                        let _ = acacia_loader::engine::handle_set_loading(frame);
                        let _ = acacia_loader::engine::handle_set_loaded(frame, data.clone());
                    }
                }
            }
            _ => {}
        }
    }
}

fn build_multi_slot_test_skeleton(
    sprite_a_id: AssetId,
    sprite_seq_1_id: AssetId,
    sprite_b_id: AssetId,
    sprites: &HashMap<AssetId, Sprite>,
) -> Handle<Skeleton2D> {
    let bones = vec![
        BoneData2D {
            name: "root".into(),
            parent: None,
            length: 0.0,
            setup: BonePose2D::IDENTITY,
            inherit: BoneInheritMode::Normal,
            skin_required: false,
        },
        BoneData2D {
            name: "tip".into(),
            parent: Some(0),
            length: 4.0,
            setup: BonePose2D::new(NodePose2D::new(Vec2::new(4.0, 0.0), 0.0, Vec2::ONE), Vec2::ZERO),
            inherit: BoneInheritMode::Normal,
            skin_required: false,
        },
    ];
    let slots = vec![
        // Slot 0: Clipping mask covering x in [0, 5], y in [-5, 5], ending at slot 1.
        SlotData2D {
            name: "clip_mask".into(),
            bone: 0,
            attachment: Some("mask".into()),
            color: Color::WHITE,
            dark_color: None,
            blend_mode: SlotBlendMode::Normal,
        },
        // Slot 1: Region spanning [-2, 2] x [-1, 1] -> clipped to [0, 2] x [-1, 1], with 2 sequence frames.
        SlotData2D {
            name: "body".into(),
            bone: 0,
            attachment: Some("torso".into()),
            color: Color::new(0.8, 1.0, 1.0, 0.5),
            dark_color: Some(Color::new(0.2, 0.1, 0.0, 1.0)),
            blend_mode: SlotBlendMode::Normal,
        },
        // Slot 2: Weighted mesh on Additive slot (outside end_slot = Some(1), so unclipped).
        SlotData2D {
            name: "glow".into(),
            bone: 0,
            attachment: Some("aura".into()),
            color: Color::WHITE,
            dark_color: None,
            blend_mode: SlotBlendMode::Additive,
        },
        // Slot 3: BoundingBox shadow slot (concave L-shape).
        SlotData2D {
            name: "shadow_box".into(),
            bone: 0,
            attachment: Some("shadow_poly".into()),
            color: Color::WHITE,
            dark_color: None,
            blend_mode: SlotBlendMode::Normal,
        },
    ];

    let influences = SkinInfluences::new(
        vec![1, 1, 2],
        vec![
            SkinInfluence { joint: 0, weight: 1.0 },
            SkinInfluence { joint: 1, weight: 1.0 },
            SkinInfluence { joint: 0, weight: 0.5 },
            SkinInfluence { joint: 1, weight: 0.5 },
        ],
    )
    .expect("valid influences");

    let entries = vec![
        StoredSkinEntry2D {
            slot: 0,
            name: "mask".into(),
            attachment: Attachment2D::Clipping(ClippingAttachment2D {
                end_slot: Some(1),
                vertices: VertexVertices2D::Local(vec![
                    Vec2::new(0.0, -5.0),
                    Vec2::new(5.0, -5.0),
                    Vec2::new(5.0, 5.0),
                    Vec2::new(0.0, 5.0),
                ]),
            }),
        },
        StoredSkinEntry2D {
            slot: 1,
            name: "torso".into(),
            attachment: Attachment2D::Region(RegionAttachment2D {
                sprite: sprite_a_id,
                offset: Vec2::ZERO,
                rotation: 0.0,
                scale: Vec2::ONE,
                size: Vec2::new(4.0, 2.0),
                color: Color::new(0.5, 1.0, 1.0, 1.0),
                sequence_frames: vec![sprite_a_id, sprite_seq_1_id],
            }),
        },
        StoredSkinEntry2D {
            slot: 2,
            name: "aura".into(),
            attachment: Attachment2D::Mesh(MeshAttachment2D {
                sprite: sprite_b_id,
                uvs: vec![Vec2::new(0.0, 1.0), Vec2::new(1.0, 1.0), Vec2::new(0.5, 0.0)],
                vertices: VertexVertices2D::Weighted {
                    influences,
                    bind_positions: vec![
                        Vec2::new(-3.0, 0.0),
                        Vec2::new(2.0, 0.0),
                        Vec2::new(0.0, 3.0),
                        Vec2::new(0.0, 3.0),
                    ],
                },
                indices: vec![0, 1, 2],
                hull_vertex_count: 3,
                color: Color::WHITE,
                parent_mesh: None,
                deform_inherit: false,
                sequence_frames: Vec::new(),
            }),
        },
        StoredSkinEntry2D {
            slot: 3,
            name: "shadow_poly".into(),
            attachment: Attachment2D::BoundingBox(BoundingBoxAttachment2D {
                vertices: VertexVertices2D::Local(vec![
                    Vec2::new(0.0, 0.0),
                    Vec2::new(4.0, 0.0),
                    Vec2::new(4.0, 1.0),
                    Vec2::new(1.0, 1.0),
                    Vec2::new(1.0, 4.0),
                    Vec2::new(0.0, 4.0),
                ]),
            }),
        },
    ];

    let stored = StoredSkeleton2D {
        version: SKELETON2D_FORMAT_VERSION,
        name: "hero".into(),
        bones,
        slots,
        default_skin: StoredSkin2D {
            version: SKELETON2D_FORMAT_VERSION,
            name: "default".into(),
            skeleton: AssetId::NIL,
            bones: Vec::new(),
            ik_constraints: Vec::new(),
            transform_constraints: Vec::new(),
            path_constraints: Vec::new(),
            physics_constraints: Vec::new(),
            entries,
        },
        ik_constraints: Vec::new(),
        transform_constraints: Vec::new(),
        path_constraints: Vec::new(),
        physics_constraints: Vec::new(),
        named_skins: Vec::new(),
        named_clips: Vec::new(),
    };
    let skel = Skeleton2D::from_stored(stored).expect("valid test skeleton");
    hydrate_skeleton_sprites(&skel, sprites);
    loaded_handle(AssetId::from_uuid(Uuid::from_u128(0x9001)), skel)
}

#[test]
fn renderer_and_shadow_caster_descriptors_round_trip_authored_fields() {
    let renderer_desc = SkeletonRenderer::component_descriptor();
    assert_eq!(renderer_desc.key.as_str(), "acacia.animation.SkeletonRenderer");
    assert_eq!(renderer_desc.dimension, ComponentDimension::Requires2D);
    assert_eq!(renderer_desc.role, RoleScope::Client);

    let shadow_desc = SkeletonShadowCaster::component_descriptor();
    assert_eq!(shadow_desc.key.as_str(), "acacia.animation.SkeletonShadowCaster");
    assert_eq!(shadow_desc.dimension, ComponentDimension::Requires2D);
    assert_eq!(shadow_desc.role, RoleScope::Any);

    let authored = SkeletonRenderer::new()
        .with_color(Color::new(0.5, 0.6, 0.7, 0.8))
        .unwrap()
        .with_dark_color(Some(Color::new(0.1, 0.2, 0.3, 1.0)))
        .unwrap()
        .with_fill(Color::new(1.0, 0.0, 0.0, 0.25))
        .unwrap()
        .with_sort_layer(SortLayer::new(3))
        .with_sort_order(SortOrder::new(-12))
        .with_visible(false)
        .with_premultiplied_alpha(false);
    let encoded = authored.encode_component();
    let decoded = crate::renderer::component::decode_validated_skeleton_renderer(&encoded).unwrap();
    assert_eq!(decoded, authored);

    assert_eq!(
        SkeletonRenderer::new().set_color(Color::new(1.5, 0.0, 0.0, 1.0)),
        Err(SkeletonRendererError::ColorOutOfRange)
    );
    assert_eq!(
        SkeletonRenderer::new().set_fill(Color::new(f32::NAN, 0.0, 0.0, 0.0)),
        Err(SkeletonRendererError::NonFiniteColor)
    );

    let shadow = SkeletonShadowCaster::from_slot("shadow_box");
    let shadow_decoded = SkeletonShadowCaster::decode_component(&shadow.encode_component()).unwrap();
    assert_eq!(shadow_decoded.source_slot(), Some("shadow_box"));

    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.world.insert_resource(NodeComponentRegistry::default());
    app.add_plugin(AnimationPlugin2D);
    app.add_plugin(SkeletonRenderPlugin2D);

    let registry = app.world.resource::<NodeComponentRegistry>();
    assert!(registry.get_by_name("SkeletonRenderer").is_some());
    assert!(registry.get_by_name("SkeletonShadowCaster").is_some());
    assert!(
        app.world
            .resource::<RenderDrawRegistry2D>()
            .contains(SKELETON2D_DRAW_CONTRIBUTOR_ID)
    );
}

#[test]
fn pipeline_blend_states_cover_all_four_slot_blend_modes_and_lit_defines() {
    let normal = blend_state_for_slot_mode(SlotBlendMode::Normal);
    assert_eq!(normal.color.src_factor, BlendFactor::One);
    assert_eq!(normal.color.dst_factor, BlendFactor::OneMinusSrcAlpha);

    let additive = blend_state_for_slot_mode(SlotBlendMode::Additive);
    assert_eq!(additive.color.src_factor, BlendFactor::One);
    assert_eq!(additive.color.dst_factor, BlendFactor::One);

    let multiply = blend_state_for_slot_mode(SlotBlendMode::Multiply);
    assert_eq!(multiply.color.src_factor, BlendFactor::Dst);
    assert_eq!(multiply.color.dst_factor, BlendFactor::OneMinusSrcAlpha);

    let screen = blend_state_for_slot_mode(SlotBlendMode::Screen);
    assert_eq!(screen.color.src_factor, BlendFactor::One);
    assert_eq!(screen.color.dst_factor, BlendFactor::OneMinusSrc);

    let unlit_non_srgb = RenderPassTarget2D {
        color_format: TextureFormat::Bgra8Unorm,
        sample_count: 1,
        space: SpriteTargetSpace::Display,
        lit: false,
    };
    let unlit_defs = skeleton_shader_defines(unlit_non_srgb, true);
    assert!(unlit_defs.contains("PREMULTIPLIED_ALPHA"));
    assert!(unlit_defs.contains("TARGET_NEEDS_SRGB_ENCODE"));
    assert!(!unlit_defs.contains("LIT"));

    let lit_non_srgb = RenderPassTarget2D {
        lit: true,
        ..unlit_non_srgb
    };
    let lit_defs = skeleton_shader_defines(lit_non_srgb, false);
    assert!(lit_defs.contains("LIT"));
    assert!(!lit_defs.contains("PREMULTIPLIED_ALPHA"));
    assert!(!lit_defs.contains("TARGET_NEEDS_SRGB_ENCODE"));
}

#[test]
fn batch_builder_batches_clipping_sequences_two_color_tints_and_separators() {
    let (id_a, sp_a) = make_loaded_sprite(0xA01, 0xB01, Rect::new(0.0, 0.0, 64.0, 32.0));
    let (id_seq1, sp_seq1) = make_loaded_sprite(0xA02, 0xB01, Rect::new(128.0, 64.0, 128.0, 64.0));
    let (id_b, sp_b) = make_loaded_sprite(0xA03, 0xB01, Rect::new(64.0, 0.0, 64.0, 64.0));
    let sprite_a_handle = loaded_handle(id_a, sp_a.clone());
    let sprites = HashMap::from([(id_a, sp_a), (id_seq1, sp_seq1), (id_b, sp_b)]);

    let skel_handle = build_multi_slot_test_skeleton(id_a, id_seq1, id_b, &sprites);

    let mut world = World::new();
    world.register_component::<Animator2D>("Animator2D");
    world.register_component::<SkeletonRenderer>("SkeletonRenderer");
    world.register_component::<Transform2D>("Transform2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");

    let skel_arc = skel_handle.get().unwrap();
    let mut animator = Animator2D::new(skel_handle);
    *animator.pose_mut() = crate::skeleton::SkeletonPose2D::new(&skel_arc);
    // Select sequence frame 1 on slot 1 ("body") -> uses `sp_seq1` rect [0.5..1.0, 0.5..1.0].
    animator.pose_mut().slot_mut(1).unwrap().sequence_index = Some(1);

    let mut renderer = SkeletonRenderer::new()
        .with_color(Color::new(0.5, 1.0, 1.0, 1.0))
        .unwrap()
        .with_fill(Color::new(0.0, 1.0, 0.0, 0.25))
        .unwrap()
        .with_sort_layer(SortLayer::new(2))
        .with_sort_order(SortOrder::new(10));
    renderer
        .set_slot_tint_override(
            1,
            SlotTintOverride2D::new(Color::new(1.0, 0.5, 1.0, 1.0), Some(Color::new(0.4, 0.2, 0.1, 1.0))).unwrap(),
        )
        .unwrap();
    // Separate at slot 2 ("glow") so part 0 renders at SortOrder(10) and part 1 at SortOrder(12).
    renderer.set_separator_slots(vec![2]).unwrap();

    let entity = world.spawn();
    world.add_component(entity, animator);
    world.add_component(entity, renderer);
    world.add_component(
        entity,
        acacia_ecs::engine::world_transform_2d(Vec2::new(10.0, 20.0), 0.0, Vec2::ONE),
    );

    prepare_skeleton_frame_2d(&mut world, None);

    let prepared = world.resource::<SkeletonPreparedFrame2D>();
    assert_eq!(
        prepared.draws.len(),
        2,
        "expected 2 draws (clipped region + additive mesh)"
    );

    let draw0 = &prepared.draws[0];
    let draw1 = &prepared.draws[1];
    assert_eq!(draw0.blend_mode, SlotBlendMode::Normal);
    assert_eq!(draw1.blend_mode, SlotBlendMode::Additive);
    assert_eq!(decode_layer(draw0.sort_key), SortLayer::new(2));
    assert_eq!(decode_order(draw0.sort_key), SortOrder::new(10));
    assert_eq!(decode_order(draw1.sort_key), SortOrder::new(12));

    // Verify an external sprite at SortLayer(2), SortOrder(11) interleaves strictly between part 0 and part 1.
    let mid_atlas = TextureAtlas::default();
    let mid_sprite_renderer = acacia_render2d::SpriteRenderer::new(sprite_a_handle)
        .with_sort_layer(SortLayer::new(2))
        .with_sort_order(SortOrder::new(11));
    let mid_key = sprite_sort_key(
        &world,
        entity,
        &mid_sprite_renderer,
        Vec2::new(10.0, 20.0),
        &mid_atlas,
        99,
    );
    assert!(
        draw0.sort_key < mid_key && mid_key < draw1.sort_key,
        "separator_slots must allow SortOrder(10..11) sprites to interleave between skeleton parts"
    );

    // Slot 1 spanned skeleton X in [-2, 2], clipped to [0, 2], translated by +10 -> world X in [10, 12].
    let draw0_indices =
        &prepared.indices[draw0.index_offset as usize..(draw0.index_offset + draw0.index_count) as usize];
    assert!(!draw0_indices.is_empty());
    for &idx in draw0_indices {
        let v = &prepared.vertices[(draw0.base_vertex + i32::from(idx)) as usize];
        assert!(
            v.world_pos[0] >= 9.999 && v.world_pos[0] <= 12.001,
            "clipped vertex world X {} escaped [10, 12]",
            v.world_pos[0]
        );
        assert_eq!(v.region_bounds, [0.5, 0.5, 1.0, 1.0]);
        assert!((v.light_color[0] - 0.2).abs() < 1e-5);
        assert!((v.light_color[1] - 0.5).abs() < 1e-5);
        assert_eq!(v.dark_color, [0.4, 0.2, 0.1, 1.0]);
        assert_eq!(v.fill_color, [0.0, 1.0, 0.0, 0.25]);
    }

    // Slot 2 ("glow") is past Clipping end_slot=Some(1), so its left vertex at skeleton X=-3 -> world X=7 survives.
    let draw1_indices =
        &prepared.indices[draw1.index_offset as usize..(draw1.index_offset + draw1.index_count) as usize];
    let min_x = draw1_indices
        .iter()
        .map(|&idx| prepared.vertices[(draw1.base_vertex + i32::from(idx)) as usize].world_pos[0])
        .fold(f32::INFINITY, f32::min);
    assert!(
        (min_x - 7.0).abs() < 1e-4,
        "slot after Clipping end_slot must not be clipped (got min_x={min_x})"
    );
}

#[cfg(feature = "lighting-2d")]
#[test]
fn shadow_sync_builds_convex_hull_or_slot_bounding_box_and_skips_unchanged_writes() {
    use acacia_light2d::ShadowCaster;

    let mut hull = Vec::new();
    compute_convex_hull_2d(
        &[
            Vec2::new(0.0, 0.0),
            Vec2::new(2.0, 0.0),
            Vec2::new(1.0, 0.5),
            Vec2::new(2.0, 2.0),
            Vec2::new(0.0, 2.0),
        ],
        &mut hull,
    );
    assert_eq!(hull.len(), 4);

    let (id_a, sp_a) = make_loaded_sprite(0xC01, 0xD01, Rect::new(0.0, 0.0, 64.0, 32.0));
    let (id_b, sp_b) = make_loaded_sprite(0xC02, 0xD01, Rect::new(0.0, 0.0, 64.0, 64.0));
    let sprites = HashMap::from([(id_a, sp_a), (id_b, sp_b)]);
    let skel_handle = build_multi_slot_test_skeleton(id_a, id_a, id_b, &sprites);
    let skel_arc = skel_handle.get().unwrap();

    let mut world = World::new();
    world.register_component::<Animator2D>("Animator2D");
    world.register_component::<SkeletonRenderer>("SkeletonRenderer");
    world.register_component::<SkeletonShadowCaster>("SkeletonShadowCaster");
    world.register_component::<ShadowCaster>("ShadowCaster");

    let mut animator = Animator2D::new(skel_handle);
    *animator.pose_mut() = crate::skeleton::SkeletonPose2D::new(&skel_arc);

    let entity = world.spawn();
    world.add_component(entity, animator);
    world.add_component(entity, SkeletonRenderer::new());
    world.add_component(entity, SkeletonShadowCaster::new());

    crate::renderer::sync_skeleton_shadow_caster_system(&mut world);
    let first_shape = world
        .get_component::<ShadowCaster>(entity)
        .map(|c| c.shape().to_vec())
        .unwrap_or_default();
    assert!(
        first_shape.len() >= 3,
        "automatic convex-hull SkeletonShadowCaster must populate ShadowCaster"
    );

    let mut reader = ChangeReader::from_cursor(world.change_cursor());
    crate::renderer::sync_skeleton_shadow_caster_system(&mut world);
    let mut changed = Vec::new();
    world.query_each_tracked::<Entity, Active, Changed<ShadowCaster>>(&mut reader, |e| {
        changed.push(e);
    });
    assert!(
        changed.is_empty(),
        "idle frame must not mark ShadowCaster changed (N27): {changed:?}"
    );

    // Switch to named concave BoundingBox slot ("shadow_box", 6 L-shaped vertices).
    world
        .get_component_mut::<SkeletonShadowCaster>(entity)
        .unwrap()
        .set_source_slot(Some("shadow_box"));
    crate::renderer::sync_skeleton_shadow_caster_system(&mut world);
    let slot_shape = world.get_component::<ShadowCaster>(entity).unwrap().shape().to_vec();
    assert_eq!(
        slot_shape.len(),
        6,
        "named BoundingBox slot must preserve all 6 concave vertices"
    );

    // Hiding SkeletonRenderer clears ShadowCaster shape without removing the component.
    world
        .get_component_mut::<SkeletonRenderer>(entity)
        .unwrap()
        .set_visible(false);
    crate::renderer::sync_skeleton_shadow_caster_system(&mut world);
    assert!(world.get_component::<ShadowCaster>(entity).unwrap().shape().is_empty());
}
