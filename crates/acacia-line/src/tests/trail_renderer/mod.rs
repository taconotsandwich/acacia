use super::*;
use acacia_ecs::{IntoSystem, System, World};

#[test]
fn component_name_matches_3d_public_api() {
    assert_eq!(TrailRenderer::name(), "TrailRenderer");
}

#[test]
fn record_respects_min_distance() {
    let mut rb = TrailRingBuffer::new(16);
    assert!(rb.record(Vec3::ZERO, 0.0, 0.5));
    // Too close: should not record
    assert!(!rb.record(Vec3::new(0.1, 0.0, 0.0), 0.1, 0.5));
    // Far enough: should record
    assert!(rb.record(Vec3::new(1.0, 0.0, 0.0), 0.2, 0.5));
    assert_eq!(rb.len(), 2);
}

#[test]
fn active_points_ordered_oldest_to_newest() {
    let mut rb = TrailRingBuffer::new(8);
    rb.record(Vec3::new(0.0, 0.0, 0.0), 0.0, 0.0);
    rb.record(Vec3::new(1.0, 0.0, 0.0), 1.0, 0.0);
    rb.record(Vec3::new(2.0, 0.0, 0.0), 2.0, 0.0);

    let points: Vec<_> = rb.active_points().collect();
    assert_eq!(points.len(), 3);
    assert_eq!(points[0].position, Vec3::new(0.0, 0.0, 0.0));
    assert_eq!(points[1].position, Vec3::new(1.0, 0.0, 0.0));
    assert_eq!(points[2].position, Vec3::new(2.0, 0.0, 0.0));
}

#[test]
fn eviction_removes_old_points() {
    let mut rb = TrailRingBuffer::new(16);
    // Insert 10 points at timestamps 0.0..9.0
    for i in 0..10 {
        rb.record(Vec3::new(i as f32, 0.0, 0.0), i as f32, 0.0);
    }
    assert_eq!(rb.len(), 10);

    // Evict with lifetime=3.0 at time=9.0 -> keep points with t >= 6.0
    rb.evict(9.0, 3.0);
    assert_eq!(rb.len(), 4); // timestamps 6,7,8,9

    let points: Vec<_> = rb.active_points().collect();
    assert_eq!(points[0].timestamp, 6.0);
    assert_eq!(points[3].timestamp, 9.0);
}

#[test]
fn eviction_all_expired_empties_buffer() {
    let mut rb = TrailRingBuffer::new(16);
    for i in 0..5 {
        rb.record(Vec3::new(i as f32, 0.0, 0.0), i as f32, 0.0);
    }

    // All points are older than lifetime at current_time=100
    rb.evict(100.0, 1.0);
    assert!(rb.is_empty());
}

#[test]
fn eviction_partial_interpolation() {
    let mut rb = TrailRingBuffer::new(16);
    rb.record(Vec3::new(0.0, 0.0, 0.0), 0.0, 0.0);
    rb.record(Vec3::new(10.0, 0.0, 0.0), 1.0, 0.0);

    // At time=1.5 with lifetime=1.0, deadline=0.5
    // Point at t=0.0 is expired, point at t=1.0 is alive.
    // Interpolation: t = (0.5 - 0.0) / (1.0 - 0.0) = 0.5
    let partial = rb.evict(1.5, 1.0);
    assert!(partial.is_some());
    let (pos, frac) = partial.unwrap();
    assert!((pos.x - 5.0).abs() < 1e-5);
    assert!((frac - 0.5).abs() < 1e-5);
    assert_eq!(rb.len(), 1);
}

#[test]
fn ring_buffer_wraps_around() {
    let mut rb = TrailRingBuffer::new(4);
    // Fill to capacity
    for i in 0..4 {
        rb.record(Vec3::new(i as f32, 0.0, 0.0), i as f32, 0.0);
    }
    assert_eq!(rb.len(), 4);

    // Evict oldest 2: deadline = 4.0 - 2.0 = 2.0
    // Points at t=0,1 are < 2.0 -> expired; t=2,3 remain
    rb.evict(4.0, 2.0);
    assert_eq!(rb.len(), 2);

    // Add 3 more (wraps around)
    for i in 4..7 {
        rb.record(Vec3::new(i as f32, 0.0, 0.0), i as f32, 0.0);
    }

    let points: Vec<_> = rb.active_points().collect();
    assert_eq!(points.len(), 5);
    assert_eq!(points[0].position.x, 2.0);
    assert_eq!(points[4].position.x, 6.0);
}

#[test]
fn clear_empties_buffer() {
    let mut rb = TrailRingBuffer::new(8);
    for i in 0..5 {
        rb.record(Vec3::new(i as f32, 0.0, 0.0), i as f32, 0.0);
    }
    rb.clear();
    assert!(rb.is_empty());
    assert_eq!(rb.len(), 0);
}

#[test]
fn grow_preserves_order() {
    // Start with capacity 4, fill it, then add more to trigger grow
    let mut rb = TrailRingBuffer::new(4);
    for i in 0..4 {
        rb.record(Vec3::new(i as f32, 0.0, 0.0), i as f32, 0.0);
    }
    // This should trigger grow
    rb.record(Vec3::new(4.0, 0.0, 0.0), 4.0, 0.0);
    assert_eq!(rb.len(), 5);

    let points: Vec<_> = rb.active_points().collect();
    for (i, p) in points.iter().enumerate() {
        assert_eq!(p.position.x, i as f32);
    }
}

#[test]
fn trail_update_records_current_position() {
    let mut trail = TrailRenderer::default();
    let update = trail.update_points(Vec3::new(1.0, 2.0, 3.0), 0.25);

    assert!(update.recorded);
    assert_eq!(trail.state.ring_buffer.len(), 1);
    let point = trail.state.ring_buffer.active_points().next().unwrap();
    assert_eq!(point.position, Vec3::new(1.0, 2.0, 3.0));
    assert_eq!(point.timestamp, 0.25);
}

#[test]
fn trail_update_respects_emitting_flag() {
    let mut trail = TrailRenderer {
        emitting: false,
        ..Default::default()
    };

    let update = trail.update_points(Vec3::X, 1.0);

    assert!(!update.recorded);
    assert!(trail.state.ring_buffer.is_empty());
}

#[test]
fn trail_update_evicts_expired_points_and_stores_partial() {
    let mut trail = TrailRenderer {
        time: 1.0,
        emitting: false,
        ..Default::default()
    };
    trail.state.ring_buffer.record(Vec3::ZERO, 0.0, 0.0);
    trail.state.ring_buffer.record(Vec3::new(10.0, 0.0, 0.0), 1.0, 0.0);

    let update = trail.update_points(Vec3::ZERO, 1.5);

    let partial = update.partial.unwrap();
    assert!((partial.position.x - 5.0).abs() < 1e-5);
    assert!((partial.timestamp - 0.5).abs() < 1e-5);
    assert_eq!(trail.state.partial_point, Some(partial));
    assert_eq!(trail.state.ring_buffer.len(), 1);
}

#[test]
fn trail_update_advances_partial_between_real_evictions() {
    let mut trail = TrailRenderer {
        time: 1.0,
        emitting: false,
        ..Default::default()
    };
    trail.state.ring_buffer.record(Vec3::ZERO, 0.0, 0.0);
    trail.state.ring_buffer.record(Vec3::new(10.0, 0.0, 0.0), 1.0, 0.0);

    trail.update_points(Vec3::ZERO, 1.5);
    let update = trail.update_points(Vec3::ZERO, 1.75);

    let partial = update.partial.unwrap();
    assert!((partial.position.x - 7.5).abs() < 1e-5);
    assert!((partial.timestamp - 0.75).abs() < 1e-5);
    assert_eq!(trail.state.partial_point, Some(partial));
}

#[test]
fn trail_update_clears_partial_when_boundary_reaches_oldest_point() {
    let mut trail = TrailRenderer {
        time: 1.0,
        emitting: false,
        ..Default::default()
    };
    trail.state.ring_buffer.record(Vec3::ZERO, 0.0, 0.0);
    trail.state.ring_buffer.record(Vec3::new(10.0, 0.0, 0.0), 1.0, 0.0);

    trail.update_points(Vec3::ZERO, 1.5);
    trail.update_points(Vec3::ZERO, 2.0);

    assert!(trail.state.partial_point.is_none());
    assert_eq!(trail.state.ring_buffer.len(), 1);
}

#[test]
fn system_autodestructs_after_recorded_points_expire() {
    let mut world = World::new();
    world.register_component::<TrailRenderer>("TrailRenderer");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.insert_resource(acacia_app::engine::TimeState::new().into_time());
    std::thread::sleep(std::time::Duration::from_millis(2));
    acacia_app::engine::TimeState::of_mut(&mut world.resource_mut::<Time>()).update();
    let initial_time = world.resource::<Time>().elapsed_time() as f32;

    let entity = world.spawn();
    let mut trail = TrailRenderer {
        time: 0.001,
        autodestruct: true,
        emitting: false,
        ..Default::default()
    };
    trail.state.ring_buffer.record(Vec3::ZERO, initial_time - 0.0005, 0.0);
    world.add_component(entity, trail);
    world.add_component(entity, WorldTransform3D::default());

    let mut system = trail_renderer_update.into_system();
    system.initialize(&mut world);
    system.run(&mut world);
    system.flush_commands(&mut world);
    assert!(world.is_alive(entity));

    std::thread::sleep(std::time::Duration::from_millis(2));
    acacia_app::engine::TimeState::of_mut(&mut world.resource_mut::<Time>()).update();
    system.run(&mut world);
    system.flush_commands(&mut world);

    assert!(!world.is_alive(entity));
}

#[test]
fn system_skips_disabled_trails() {
    let mut world = World::new();
    world.register_component::<TrailRenderer>("TrailRenderer");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.insert_resource(acacia_app::engine::TimeState::new().into_time());
    let entity = world.spawn();
    world.add_component(entity, TrailRenderer { ..Default::default() });
    world.add_component(entity, WorldTransform3D::default());

    world.set_component_enabled::<TrailRenderer>(entity, false);
    let mut system = trail_renderer_update.into_system();
    system.initialize(&mut world);
    system.run(&mut world);

    let trail = world.get_component::<TrailRenderer>(entity).unwrap();
    assert!(trail.state.ring_buffer.is_empty());
}

#[test]
fn clear_removes_ring_and_partial_points() {
    let mut trail = TrailRenderer::default();
    trail.state.ring_buffer.record(Vec3::ZERO, 0.0, 0.0);
    trail.state.partial_point = Some(TrailPoint {
        position: Vec3::X,
        timestamp: 0.5,
    });

    trail.clear();

    assert!(trail.state.ring_buffer.is_empty());
    assert!(trail.state.partial_point.is_none());
}

#[test]
fn system_samples_transform_position() {
    let mut world = World::new();
    world.register_component::<TrailRenderer>("TrailRenderer");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    let entity = world.spawn();
    world.add_component(entity, TrailRenderer::default());
    world.add_component(
        entity,
        acacia_ecs::engine::world_transform_3d(Vec3::new(2.0, 3.0, 4.0), glam::Quat::IDENTITY, glam::Vec3::ONE),
    );

    let mut system = trail_renderer_update.into_system();
    system.initialize(&mut world);
    system.run(&mut world);

    let trail = world.get_component::<TrailRenderer>(entity).unwrap();
    let point = trail.state.ring_buffer.active_points().next().unwrap();
    assert_eq!(point.position, Vec3::new(2.0, 3.0, 4.0));
}

#[test]
fn system_autodestructs_empty_non_emitting_trail() {
    let mut world = World::new();
    world.register_component::<TrailRenderer>("TrailRenderer");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    let entity = world.spawn();
    world.add_component(
        entity,
        TrailRenderer {
            autodestruct: true,
            emitting: false,
            ..Default::default()
        },
    );
    world.add_component(entity, WorldTransform3D::default());

    let mut system = trail_renderer_update.into_system();
    system.initialize(&mut world);
    system.run(&mut world);
    system.flush_commands(&mut world);

    assert!(!world.is_alive(entity));
}

#[test]
fn rebuild_ribbon_uses_oldest_to_newest_gradient() {
    let mut trail = TrailRenderer {
        start_width: 2.0,
        end_width: 0.5,
        start_color: acacia_core::Color::new(1.0, 0.5, 0.25, 1.0),
        end_color: acacia_core::Color::new(0.0, 0.0, 1.0, 0.25),
        ..Default::default()
    };
    trail.state.ring_buffer.record(Vec3::ZERO, 0.0, 0.0);
    trail.state.ring_buffer.record(Vec3::X, 1.0, 0.0);
    trail.state.ring_buffer.record(Vec3::X * 2.0, 2.0, 0.0);

    assert!(trail.rebuild_ribbon(Vec3::Z));

    assert_eq!(trail.state.ribbon.vertex_count(), 12);
    let points = trail.state.ribbon.points();
    assert_eq!(points.len(), 3);
    assert!((points[0].width - 0.5).abs() < 1e-5);
    assert!((points[2].width - 2.0).abs() < 1e-5);
    // The linear light of the sRGB colors; the alpha as it stands.
    for (point, light) in [
        (points[0], glam::Vec4::new(0.0, 0.0, 1.0, 0.25)),
        (points[2], glam::Vec4::new(1.0, 0.214_041_14, 0.050_876_09, 1.0)),
    ] {
        let drawn = glam::Vec4::from_array(point.color);
        assert!(drawn.abs_diff_eq(light, 1e-6), "{drawn}");
    }
}

#[test]
fn rebuild_ribbon_includes_lifetime_boundary_point() {
    let mut trail = TrailRenderer {
        state: TrailRendererState {
            partial_point: Some(TrailPoint {
                position: Vec3::ZERO,
                timestamp: 0.5,
            }),
            ..Default::default()
        },
        ..Default::default()
    };
    trail.state.ring_buffer.record(Vec3::X, 1.0, 0.0);

    assert!(trail.rebuild_ribbon(Vec3::Z));

    assert_eq!(trail.state.ribbon.points().len(), 2);
    assert_eq!(trail.state.ribbon.points()[0].position, [0.0, 0.0, 0.0]);
    assert_eq!(trail.state.ribbon.vertex_count(), 6);
}

#[test]
fn rebuild_ribbon_honors_trail_rounding() {
    let mut trail = TrailRenderer {
        corner_vertices: 1,
        end_cap_vertices: 1,
        ..Default::default()
    };
    trail.state.ring_buffer.record(Vec3::NEG_X, 0.0, 0.0);
    trail.state.ring_buffer.record(Vec3::ZERO, 1.0, 0.0);
    trail.state.ring_buffer.record(Vec3::Y, 2.0, 0.0);

    assert!(trail.rebuild_ribbon(Vec3::Z));

    assert_eq!(trail.state.ribbon.vertex_count(), 36);
}

#[test]
fn clear_removes_the_ribbon() {
    let mut trail = TrailRenderer::default();
    trail.state.ring_buffer.record(Vec3::ZERO, 0.0, 0.0);
    trail.state.ring_buffer.record(Vec3::X, 1.0, 0.0);
    trail.rebuild_ribbon(Vec3::Z);
    assert!(!trail.state.ribbon.is_empty());

    trail.clear();

    assert!(trail.state.ribbon.is_empty());
    assert!(!trail.rebuild_ribbon(Vec3::Z));
}

#[test]
fn rebuild_ribbon_clears_when_points_drop_below_two_and_deduplicates_coincident_points() {
    let mut trail = TrailRenderer::default();
    assert!(!trail.rebuild_ribbon(Vec3::Z));

    trail.state.partial_point = Some(TrailPoint {
        position: Vec3::ZERO,
        timestamp: 0.0,
    });
    trail.state.ring_buffer.record(Vec3::ZERO, 0.5, 0.0);
    trail.state.ring_buffer.record(Vec3::X, 1.0, 0.0);
    assert!(trail.rebuild_ribbon(Vec3::Z));
    assert_eq!(trail.state.ribbon.points().len(), 2);

    trail.state.partial_point = None;
    trail.state.ring_buffer.evict(10.0, 1.0);
    assert!(trail.rebuild_ribbon(Vec3::Z));
    assert!(trail.state.ribbon.is_empty());
}

#[test]
fn movement_is_sampled_at_subframe_positions_and_times() {
    let mut trail = TrailRenderer {
        min_vertex_distance: 2.0,
        ..Default::default()
    };
    let first = trail.update_points(Vec3::ZERO, 0.0);
    let moved = trail.update_points(Vec3::X * 10.0, 1.0);

    assert_eq!(first.recorded_points, 1);
    assert_eq!(moved.recorded_points, 5);
    let points: Vec<_> = trail.state.ring_buffer.active_points().copied().collect();
    assert_eq!(points.len(), 6);
    for (index, point) in points.iter().enumerate() {
        assert!((point.position.x - index as f32 * 2.0).abs() < 1e-5);
        assert!((point.timestamp - index as f32 * 0.2).abs() < 1e-5);
    }
}

#[test]
fn subframe_sampling_carries_distance_between_updates() {
    let mut trail = TrailRenderer {
        min_vertex_distance: 1.0,
        ..Default::default()
    };
    trail.update_points(Vec3::ZERO, 0.0);

    let short = trail.update_points(Vec3::X * 0.6, 0.6);
    let crossing = trail.update_points(Vec3::X * 1.4, 1.4);

    assert_eq!(short.recorded_points, 0);
    assert!(!short.recorded);
    assert_eq!(crossing.recorded_points, 1);
    let points: Vec<_> = trail.state.ring_buffer.active_points().copied().collect();
    assert_eq!(points.len(), 2);
    assert!((points[1].position.x - 1.0).abs() < 1e-5);
    assert!((points[1].timestamp - 1.0).abs() < 1e-5);
}

#[test]
fn ribbon_uses_current_head_before_next_fixed_sample() {
    let mut trail = TrailRenderer {
        min_vertex_distance: 1.0,
        ..Default::default()
    };
    trail.update_points(Vec3::ZERO, 0.0);
    trail.update_points(Vec3::X * 0.5, 0.5);

    assert!(trail.rebuild_ribbon(Vec3::Z));

    assert_eq!(trail.state.ring_buffer.len(), 1);
    assert_eq!(trail.state.ribbon.vertex_count(), 6);
    let head = Vec3::from(trail.state.ribbon.points()[1].position);
    assert!((head.x - 0.5).abs() < 1e-5);
}

#[test]
fn stopped_emission_resets_interpolation_segment() {
    let mut trail = TrailRenderer {
        min_vertex_distance: 1.0,
        ..Default::default()
    };
    trail.update_points(Vec3::ZERO, 0.0);
    trail.emitting = false;
    trail.update_points(Vec3::X * 100.0, 1.0);
    trail.emitting = true;

    let resumed = trail.update_points(Vec3::X * 101.0, 2.0);

    assert_eq!(resumed.recorded_points, 1);
    let points: Vec<_> = trail.state.ring_buffer.active_points().copied().collect();
    assert_eq!(points.len(), 2);
    assert_eq!(points[1].position, Vec3::X * 101.0);
}

#[test]
fn sampling_per_update_is_bounded() {
    let mut trail = TrailRenderer {
        min_vertex_distance: 1e-6,
        ..Default::default()
    };
    trail.update_points(Vec3::ZERO, 0.0);

    let moved = trail.update_points(Vec3::X, 1.0);

    assert_eq!(moved.recorded_points, MAX_TRAIL_SAMPLES_PER_UPDATE);
    assert_eq!(trail.state.ring_buffer.len(), MAX_TRAIL_SAMPLES_PER_UPDATE + 1);
}

#[test]
fn clear_resets_subframe_sampling_state() {
    let mut trail = TrailRenderer {
        min_vertex_distance: 1.0,
        ..Default::default()
    };
    trail.update_points(Vec3::ZERO, 0.0);
    trail.update_points(Vec3::X * 0.5, 0.5);
    trail.clear();

    let update = trail.update_points(Vec3::X * 10.0, 1.0);

    assert_eq!(update.recorded_points, 1);
    assert_eq!(trail.state.ring_buffer.len(), 1);
}

#[test]
fn deactivation_drops_recorded_points_and_inactive_trails_stop_sampling() {
    let mut world = World::new();
    world.register_component::<TrailRenderer>("TrailRenderer");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    let entity = world.spawn();
    world.add_component(entity, TrailRenderer::default());
    world.add_component(entity, WorldTransform3D::default());
    let mut update = trail_renderer_update.into_system();
    update.initialize(&mut world);
    let mut clear = trail_renderer_clear_deactivated.into_system();
    clear.initialize(&mut world);
    update.run(&mut world);
    assert!(
        !world
            .get_component::<TrailRenderer>(entity)
            .unwrap()
            .state
            .ring_buffer
            .is_empty()
    );

    world.set_active(entity, false);
    clear.run(&mut world);
    update.run(&mut world);

    let trail = world.get_component::<TrailRenderer>(entity).unwrap();
    assert!(trail.state.ring_buffer.is_empty());
    assert!(trail.state.partial_point.is_none());
}
