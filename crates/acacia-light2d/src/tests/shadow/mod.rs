use super::*;
use acacia_core::Vector2;
use acacia_core::engine::EntityBits;
use acacia_core::engine::ToScript;
use glam::Vec2;

fn caster_square(half: f32) -> ShadowCaster {
    ShadowCaster {
        shape: vec![
            Vector2::new(-half, -half),
            Vector2::new(half, -half),
            Vector2::new(half, half),
            Vector2::new(-half, half),
        ],
    }
}

#[test]
fn collect_world_edges_skips_empty_shape() {
    let mut out = Vec::new();
    collect_world_edges(
        &WorldTransform2D::identity(),
        &ShadowCaster { shape: Vec::new() },
        &mut out,
    );
    assert!(out.is_empty());
}

#[test]
fn collect_world_edges_emits_closed_loop() {
    let mut out = Vec::new();
    collect_world_edges(&WorldTransform2D::identity(), &caster_square(1.0), &mut out);
    assert_eq!(out.len(), 4, "square emits 4 closed edges");
    // Final edge wraps back to vertex 0.
    let last = out.last().unwrap();
    assert_eq!(last.end(), Vec2::new(-1.0, -1.0));
}

#[test]
fn collect_world_edges_applies_world_transform() {
    let mut out = Vec::new();
    let transform = acacia_ecs::engine::world_transform_2d(Vec2::new(10.0, 5.0), 0.0, Vec2::ONE);
    collect_world_edges(&transform, &caster_square(1.0), &mut out);
    // First vertex (-1,-1) moved to world (9,4).
    assert_eq!(out[0].start(), Vec2::new(9.0, 4.0));
}

#[test]
fn edge_aabb_test_accepts_close_edge() {
    let edge = ShadowCasterEdge::new(Vec2::new(0.0, 0.0), Vec2::new(2.0, 0.0));
    assert!(edge_intersects_light_aabb(&edge, Vec2::new(1.0, 0.0), 3.0));
}

#[test]
fn edge_aabb_test_rejects_far_edge() {
    let edge = ShadowCasterEdge::new(Vec2::new(50.0, 50.0), Vec2::new(60.0, 60.0));
    assert!(!edge_intersects_light_aabb(&edge, Vec2::new(0.0, 0.0), 5.0,));
}

#[test]
fn shadow_prepared_frame_slot_lookup() {
    let mut frame = ShadowPreparedFrame::default();
    frame.light_entities.push(Entity::new(5, 1));
    frame.light_kinds.push(ShadowLightKind::Point);
    frame.light_entities.push(Entity::new(5, 1));
    frame.light_kinds.push(ShadowLightKind::Spot);
    frame.light_entities.push(Entity::new(9, 1));
    frame.light_kinds.push(ShadowLightKind::Point);
    assert_eq!(frame.slot_index_for(Entity::new(5, 1), ShadowLightKind::Point), 0.0);
    assert_eq!(frame.slot_index_for(Entity::new(5, 1), ShadowLightKind::Spot), 1.0);
    assert_eq!(frame.slot_index_for(Entity::new(9, 1), ShadowLightKind::Point), 2.0);
    assert_eq!(frame.slot_index_for(Entity::new(9, 1), ShadowLightKind::Spot), -1.0);
    assert_eq!(frame.slot_index_for(Entity::new(99, 1), ShadowLightKind::Point), -1.0);
}

#[test]
fn shadow_light_range_packs_to_vec4_u32() {
    let r = ShadowLightRange::new(7, 3);
    assert_eq!(r.data, [7, 3, 0, 0]);
    assert_eq!(r.start(), 7);
    assert_eq!(r.count(), 3);
}

#[test]
fn shadow_light_slot_packs_pos_and_radius() {
    let s = ShadowLightSlot::new(Vec2::new(1.5, -2.0), 4.0);
    assert_eq!(s.data, [1.5, -2.0, 0.0, 4.0]);
}

#[test]
fn shadow_caster_edge_is_pod_16_bytes() {
    assert_eq!(std::mem::size_of::<ShadowCasterEdge>(), 16);
}

// -- Driven through a World so we can prove the full pipeline ----------

use acacia_ecs::world::World;
use acacia_ecs::{IntoSystem, System};

fn run_prepare(world: &mut World) {
    let mut system = prepare_shadow_frame.into_system();
    system.initialize(world);
    system.run(world);
}

fn world_with_components() -> World {
    let mut world = World::new();
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<ShadowCaster>("ShadowCaster");
    world.register_component::<PointLight2D>("PointLight2D");
    world.register_component::<SpotLight2D>("SpotLight2D");
    world.insert_resource(ShadowPreparedFrame::default());
    world
}

#[test]
fn prepare_no_op_without_resource() {
    let mut world = World::new();
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<ShadowCaster>("ShadowCaster");
    world.register_component::<PointLight2D>("PointLight2D");
    // ShadowPreparedFrame deliberately absent.
    run_prepare(&mut world);
    assert!(world.get_resource::<ShadowPreparedFrame>().is_none());
}

#[test]
fn prepare_skips_empty_polygon() {
    let mut world = world_with_components();

    let occluder = world.spawn();
    world.add_component(occluder, WorldTransform2D::identity());
    world.add_component(occluder, ShadowCaster { shape: Vec::new() });

    let light = world.spawn();
    world.add_component(
        light,
        acacia_ecs::engine::world_transform_2d(Vec2::ZERO, 0.0, glam::Vec2::ONE),
    );
    world.add_component(light, PointLight2D::default());

    run_prepare(&mut world);

    let frame = world.resource::<ShadowPreparedFrame>();
    assert!(frame.edges.is_empty(), "empty polygon should emit no edges");
    // No edges => no slot used.
    assert!(frame.light_entities.is_empty());
}

#[test]
fn prepare_collects_world_space_edges_for_one_light() {
    let mut world = world_with_components();

    let occluder = world.spawn();
    world.add_component(
        occluder,
        acacia_ecs::engine::world_transform_2d(Vec2::new(2.0, 0.0), 0.0, glam::Vec2::ONE),
    );
    world.add_component(occluder, caster_square(1.0));

    let light = world.spawn();
    world.add_component(
        light,
        acacia_ecs::engine::world_transform_2d(Vec2::ZERO, 0.0, glam::Vec2::ONE),
    );
    world.add_component(
        light,
        PointLight2D {
            radius: 10.0,
            ..Default::default()
        },
    );

    run_prepare(&mut world);
    let frame = world.resource::<ShadowPreparedFrame>();

    assert_eq!(frame.edges.len(), 4, "square has 4 edges");
    assert_eq!(frame.light_entities.len(), 1);
    assert_eq!(frame.light_ranges.len(), 1);
    assert_eq!(frame.light_ranges[0].start(), 0);
    assert_eq!(frame.light_ranges[0].count(), 4);
    // First edge's start moved by the +2 world offset.
    assert_eq!(frame.edges[0].start(), Vec2::new(1.0, -1.0));
}

#[test]
fn prepare_caps_at_16_lights() {
    let mut world = world_with_components();

    // Add one occluder near origin so every light's AABB intersects.
    let occluder = world.spawn();
    world.add_component(occluder, WorldTransform2D::identity());
    world.add_component(occluder, caster_square(0.5));

    for _ in 0..20 {
        let light = world.spawn();
        world.add_component(
            light,
            acacia_ecs::engine::world_transform_2d(Vec2::ZERO, 0.0, glam::Vec2::ONE),
        );
        world.add_component(
            light,
            PointLight2D {
                radius: 100.0,
                ..Default::default()
            },
        );
    }

    run_prepare(&mut world);
    let frame = world.resource::<ShadowPreparedFrame>();

    assert_eq!(
        frame.light_entities.len(),
        SHADOW_LIGHT_SOFT_CAP,
        "exactly 16 of the 20 lights kept after the cap"
    );
    assert_eq!(frame.light_ranges.len(), SHADOW_LIGHT_SOFT_CAP);
    assert_eq!(frame.light_slots.len(), SHADOW_LIGHT_SOFT_CAP);
}

#[test]
fn prepare_skips_non_casting_lights_and_frees_slots_for_casting_lights() {
    let mut world = world_with_components();

    let occluder = world.spawn();
    world.add_component(occluder, WorldTransform2D::identity());
    world.add_component(occluder, caster_square(0.5));

    let mut non_casters = Vec::with_capacity(SHADOW_LIGHT_SOFT_CAP);
    for _ in 0..SHADOW_LIGHT_SOFT_CAP {
        let light = world.spawn();
        world.add_component(
            light,
            acacia_ecs::engine::world_transform_2d(Vec2::ZERO, 0.0, glam::Vec2::ONE),
        );
        world.add_component(
            light,
            PointLight2D::default()
                .with_radius(100.0)
                .unwrap()
                .with_casts_shadows(false),
        );
        non_casters.push(light);
    }

    let caster_light = world.spawn();
    world.add_component(
        caster_light,
        acacia_ecs::engine::world_transform_2d(Vec2::ZERO, 0.0, glam::Vec2::ONE),
    );
    world.add_component(caster_light, PointLight2D::default().with_radius(100.0).unwrap());

    run_prepare(&mut world);
    let frame = world.resource::<ShadowPreparedFrame>();

    assert_eq!(
        frame.light_entities,
        vec![caster_light],
        "non-casting lights must take no shadow slot so later casting lights still get one"
    );
    assert_eq!(frame.slot_index_for(caster_light, ShadowLightKind::Point), 0.0);
    for non_caster in non_casters {
        assert_eq!(frame.slot_index_for(non_caster, ShadowLightKind::Point), -1.0);
    }
}

#[test]
fn prepare_gives_freed_slot_to_17th_light_when_one_switches_casts_shadows_off() {
    let mut world = world_with_components();

    let occluder = world.spawn();
    world.add_component(occluder, WorldTransform2D::identity());
    world.add_component(occluder, caster_square(0.5));

    let mut lights = Vec::with_capacity(SHADOW_LIGHT_SOFT_CAP + 1);
    for _ in 0..=SHADOW_LIGHT_SOFT_CAP {
        let light = world.spawn();
        world.add_component(
            light,
            acacia_ecs::engine::world_transform_2d(Vec2::ZERO, 0.0, glam::Vec2::ONE),
        );
        world.add_component(light, PointLight2D::default().with_radius(100.0).unwrap());
        lights.push(light);
    }

    run_prepare(&mut world);
    {
        let frame = world.resource::<ShadowPreparedFrame>();
        assert_eq!(frame.light_entities.len(), SHADOW_LIGHT_SOFT_CAP);
        assert_eq!(
            frame.slot_index_for(lights[SHADOW_LIGHT_SOFT_CAP], ShadowLightKind::Point),
            -1.0,
            "17th casting light has no slot while first 16 cast"
        );
    }

    world
        .get_component_mut::<PointLight2D>(lights[0])
        .unwrap()
        .set_casts_shadows(false);

    run_prepare(&mut world);
    let frame = world.resource::<ShadowPreparedFrame>();
    assert_eq!(frame.light_entities.len(), SHADOW_LIGHT_SOFT_CAP);
    assert_eq!(frame.slot_index_for(lights[0], ShadowLightKind::Point), -1.0);
    assert!(
        frame.slot_index_for(lights[SHADOW_LIGHT_SOFT_CAP], ShadowLightKind::Point) >= 0.0,
        "switching one light's casts_shadows off must give its slot to the 17th light"
    );
}

#[test]
fn prepare_keeps_shadow_slot_when_shadow_strength_is_zero() {
    let mut world = world_with_components();

    let occluder = world.spawn();
    world.add_component(occluder, WorldTransform2D::identity());
    world.add_component(occluder, caster_square(0.5));

    let light = world.spawn();
    world.add_component(
        light,
        acacia_ecs::engine::world_transform_2d(Vec2::ZERO, 0.0, glam::Vec2::ONE),
    );
    world.add_component(
        light,
        PointLight2D::default()
            .with_radius(100.0)
            .and_then(|l| l.with_shadow_strength(0.0))
            .unwrap(),
    );

    run_prepare(&mut world);
    let frame = world.resource::<ShadowPreparedFrame>();
    assert_eq!(
        frame.slot_index_for(light, ShadowLightKind::Point),
        0.0,
        "shadow_strength=0 must keep its shadow-map slot while casts_shadows is true"
    );
}

#[test]
fn prepare_caps_edges_at_max_shadow_edges_2d() {
    // 1024-edge cap divided across many lights: every light's range must
    // stay valid against `prepared.edges.len()`. Construct a scene whose
    // raw edge demand exceeds the cap and assert the cap is enforced.
    let mut world = world_with_components();

    // 8 occluders of 256 edges each (using high-vertex-count polygons via
    // a stretched ring) -> ~2048 raw edges, double the cap.
    for i in 0..8 {
        let occluder = world.spawn();
        world.add_component(
            occluder,
            acacia_ecs::engine::world_transform_2d(Vec2::new(i as f32 * 0.1, 0.0), 0.0, glam::Vec2::ONE),
        );
        let mut shape = Vec::with_capacity(256);
        for k in 0..256 {
            let theta = k as f32 / 256.0 * std::f32::consts::TAU;
            shape.push(Vec2::new(theta.cos() * 0.1, theta.sin() * 0.1));
        }
        world.add_component(
            occluder,
            ShadowCaster {
                shape: shape.to_script(),
            },
        );
    }

    // 4 wide-radius lights so every edge passes AABB cull.
    for _ in 0..4 {
        let light = world.spawn();
        world.add_component(
            light,
            acacia_ecs::engine::world_transform_2d(Vec2::ZERO, 0.0, glam::Vec2::ONE),
        );
        world.add_component(
            light,
            PointLight2D {
                radius: 1000.0,
                ..Default::default()
            },
        );
    }

    run_prepare(&mut world);
    let frame = world.resource::<ShadowPreparedFrame>();

    assert!(
        frame.edges.len() <= MAX_SHADOW_EDGES_2D,
        "edge buffer must stay within MAX_SHADOW_EDGES_2D ({}); got {}",
        MAX_SHADOW_EDGES_2D,
        frame.edges.len()
    );
    // Every range must point into the (truncated) edge buffer.
    let n = frame.edges.len() as u32;
    for r in &frame.light_ranges {
        assert!(
            r.start() + r.count() <= n,
            "range [{}, {}) exceeds edges.len() = {}",
            r.start(),
            r.start() + r.count(),
            n
        );
    }
}

#[test]
fn prepare_skips_lights_with_no_relevant_edges() {
    let mut world = world_with_components();

    // Occluder near origin.
    let occluder = world.spawn();
    world.add_component(occluder, WorldTransform2D::identity());
    world.add_component(occluder, caster_square(0.5));

    // Light near origin: should get a slot.
    let near = world.spawn();
    world.add_component(
        near,
        acacia_ecs::engine::world_transform_2d(Vec2::ZERO, 0.0, glam::Vec2::ONE),
    );
    world.add_component(
        near,
        PointLight2D {
            radius: 5.0,
            ..Default::default()
        },
    );

    // Light far away with a small radius: AABB shouldn't intersect the
    // occluder's edges, so this light gets no slot.
    let far = world.spawn();
    world.add_component(
        far,
        acacia_ecs::engine::world_transform_2d(Vec2::new(1000.0, 1000.0), 0.0, glam::Vec2::ONE),
    );
    world.add_component(
        far,
        PointLight2D {
            radius: 1.0,
            ..Default::default()
        },
    );

    run_prepare(&mut world);
    let frame = world.resource::<ShadowPreparedFrame>();

    assert_eq!(frame.light_entities.len(), 1, "only the near light kept");
    assert_eq!(frame.light_entities[0], near);
}

#[test]
fn prepare_combines_generated_occluders_with_authored_casters_and_skips_inactive() {
    let mut world = world_with_components();

    let entity = world.spawn();
    world.add_component(entity, WorldTransform2D::identity());
    // Authored square: 4 edges.
    world.add_component(entity, caster_square(1.0));

    let inactive_entity = world.spawn();
    world.add_component(inactive_entity, WorldTransform2D::identity());
    world.set_active(inactive_entity, false);

    let mut generated = GeneratedShadowOccluders2D::new();
    generated.set_source(
        "test::skeleton",
        vec![
            (
                entity,
                vec![Vec2::new(0.0, 0.0), Vec2::new(2.0, 0.0), Vec2::new(1.0, 2.0)],
            ),
            (
                inactive_entity,
                vec![Vec2::new(-1.0, -1.0), Vec2::new(1.0, -1.0), Vec2::new(0.0, 1.0)],
            ),
        ],
    );
    world.insert_resource(generated);

    let light = world.spawn();
    world.add_component(
        light,
        acacia_ecs::engine::world_transform_2d(Vec2::ZERO, 0.0, glam::Vec2::ONE),
    );
    world.add_component(
        light,
        PointLight2D {
            radius: 20.0,
            ..Default::default()
        },
    );

    run_prepare(&mut world);
    assert_eq!(
        world.resource::<ShadowPreparedFrame>().edges.len(),
        7,
        "4 authored square edges + 3 active generated triangle edges must both cast while inactive entity is skipped"
    );

    // Replacing the generated source with empty drops the 3 generated edges while keeping the 4 authored edges.
    world
        .resource_mut::<GeneratedShadowOccluders2D>()
        .set_source("test::skeleton", Vec::new());
    run_prepare(&mut world);
    assert_eq!(
        world.resource::<ShadowPreparedFrame>().edges.len(),
        4,
        "clearing generated occluders leaves authored ShadowCaster untouched"
    );
}

#[test]
fn prepare_gives_spot_light_a_shadow_slot() {
    let mut world = world_with_components();

    let occluder = world.spawn();
    world.add_component(occluder, WorldTransform2D::identity());
    world.add_component(occluder, caster_square(1.0));

    let spot = world.spawn();
    world.add_component(spot, WorldTransform2D::identity());
    world.add_component(spot, SpotLight2D::default().with_radius(10.0).unwrap());

    run_prepare(&mut world);
    let frame = world.resource::<ShadowPreparedFrame>();
    assert_eq!(
        frame.light_entities,
        vec![spot],
        "SpotLight2D must receive a shadow slot"
    );
    assert_eq!(frame.light_kinds, vec![ShadowLightKind::Spot]);
    assert_eq!(frame.slot_index_for(spot, ShadowLightKind::Spot), 0.0);
    assert_eq!(frame.slot_index_for(spot, ShadowLightKind::Point), -1.0);
}

#[test]
fn prepare_assigns_two_slots_to_point_and_spot_on_same_entity() {
    let mut world = world_with_components();

    let occluder = world.spawn();
    world.add_component(occluder, WorldTransform2D::identity());
    world.add_component(occluder, caster_square(1.0));

    let dual = world.spawn();
    world.add_component(dual, WorldTransform2D::identity());
    world.add_component(dual, PointLight2D::default().with_radius(10.0).unwrap());
    world.add_component(dual, SpotLight2D::default().with_radius(12.0).unwrap());

    run_prepare(&mut world);
    let frame = world.resource::<ShadowPreparedFrame>();
    assert_eq!(frame.light_entities, vec![dual, dual]);
    assert_eq!(frame.light_kinds, vec![ShadowLightKind::Point, ShadowLightKind::Spot]);
    assert_eq!(frame.slot_index_for(dual, ShadowLightKind::Point), 0.0);
    assert_eq!(frame.slot_index_for(dual, ShadowLightKind::Spot), 1.0);
}

#[test]
fn prepare_shares_16_slots_between_point_and_spot_and_hands_freed_slot_to_17th() {
    let mut world = world_with_components();

    let occluder = world.spawn();
    world.add_component(occluder, WorldTransform2D::identity());
    world.add_component(occluder, caster_square(0.5));

    let mut lights = Vec::with_capacity(SHADOW_LIGHT_SOFT_CAP + 1);
    for i in 0..=SHADOW_LIGHT_SOFT_CAP {
        let entity = world.spawn();
        world.add_component(entity, WorldTransform2D::identity());
        let kind = if i % 2 == 0 {
            world.add_component(entity, PointLight2D::default().with_radius(100.0).unwrap());
            ShadowLightKind::Point
        } else {
            world.add_component(entity, SpotLight2D::default().with_radius(100.0).unwrap());
            ShadowLightKind::Spot
        };
        lights.push((entity, kind));
    }

    run_prepare(&mut world);
    {
        let frame = world.resource::<ShadowPreparedFrame>();
        assert_eq!(frame.light_entities.len(), SHADOW_LIGHT_SOFT_CAP);
        assert_eq!(
            frame.slot_index_for(lights[SHADOW_LIGHT_SOFT_CAP].0, lights[SHADOW_LIGHT_SOFT_CAP].1),
            -1.0,
            "17th mixed light has no slot while first 16 hold the shared budget"
        );
    }

    world
        .get_component_mut::<SpotLight2D>(lights[1].0)
        .unwrap()
        .set_casts_shadows(false);

    run_prepare(&mut world);
    let frame = world.resource::<ShadowPreparedFrame>();
    assert_eq!(frame.light_entities.len(), SHADOW_LIGHT_SOFT_CAP);
    assert_eq!(frame.slot_index_for(lights[1].0, ShadowLightKind::Spot), -1.0);
    assert!(
        frame.slot_index_for(lights[SHADOW_LIGHT_SOFT_CAP].0, lights[SHADOW_LIGHT_SOFT_CAP].1) >= 0.0,
        "turning one SpotLight2D off must give its shared slot to the 17th light"
    );
}
