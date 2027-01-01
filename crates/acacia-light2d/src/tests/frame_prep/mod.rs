use super::*;
use acacia_core::Vector2;
use acacia_ecs::Transform2D;
use acacia_ecs::world::World;
use glam::{Vec2, Vec3};

/// The records of one light of every kind, all of `color`: ambient,
/// directional and point.
fn records_with_color(color: Color) -> [GpuLight2D; 3] {
    let mut world = World::new();
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<AmbientLight>("AmbientLight");
    world.register_component::<DirectionalLight2D>("DirectionalLight2D");
    world.register_component::<PointLight2D>("PointLight2D");
    let ambient = world.spawn();
    world.add_component(
        ambient,
        AmbientLight::default()
            .with_color(color)
            .and_then(|light| light.with_intensity(0.5))
            .unwrap(),
    );
    let directional = world.spawn();
    world.add_component(directional, WorldTransform2D::default());
    world.add_component(
        directional,
        DirectionalLight2D::default()
            .with_color(color)
            .and_then(|light| light.with_intensity(2.0))
            .and_then(|light| light.with_direction(Vector2::new(3.0, 4.0)))
            .unwrap(),
    );
    let point = world.spawn();
    world.add_component(
        point,
        acacia_ecs::engine::world_transform_2d(Vec2::new(3.0, 4.0), 0.0, Vec2::ONE),
    );
    world.add_component(
        point,
        PointLight2D::default()
            .with_color(color)
            .and_then(|light| light.with_intensity(3.0))
            .and_then(|light| light.with_radius(6.0))
            .and_then(|light| light.with_falloff(1.5))
            .map(|light| light.with_falloff_bands(4))
            .and_then(|light| light.with_dither(0.75))
            .and_then(|light| light.with_shadow_strength(0.6))
            .and_then(|light| light.with_shadow_softness(0.3))
            .unwrap(),
    );
    visible_lights(&world, None).try_into().expect("one record per light")
}

#[test]
fn a_light_uploads_the_linear_light_of_its_srgb_color() {
    let records = records_with_color(Color::new(1.0, 0.5, 0.25, 1.0));
    for (record, intensity) in records.iter().zip([0.5, 2.0, 3.0]) {
        let [r, g, b, uploaded] = record.color_intensity;
        // The linear light of sRGB 1, 0.5 and 0.25.
        assert!(
            Vec3::new(r, g, b).abs_diff_eq(Vec3::new(1.0, 0.214_041_14, 0.050_876_09), 1e-6),
            "{record:?}"
        );
        assert_eq!(uploaded, intensity, "an intensity is linear as authored");
    }
}

#[test]
fn a_white_light_uploads_as_it_is() {
    let [ambient, directional, point] = records_with_color(Color::WHITE);

    assert_eq!(ambient.color_intensity, [1.0, 1.0, 1.0, 0.5]);
    assert_eq!(ambient.direction_type, [0.0, 0.0, 0.0, LIGHT_2D_TYPE_AMBIENT]);
    assert_eq!(ambient.position_range, [0.0; 4]);
    assert_eq!(ambient.spot_angles, [0.0; 4]);
    assert_eq!(ambient.shadow_cone, [0.0; 4]);
    assert_eq!(ambient.target_layers_lo, [u32::MAX; 4]);
    assert_eq!(ambient.target_layers_hi, [u32::MAX; 4]);

    assert_eq!(directional.color_intensity, [1.0, 1.0, 1.0, 2.0]);
    let [x, y, z, kind] = directional.direction_type;
    assert!(Vec3::new(x, y, z).abs_diff_eq(Vec3::new(0.6, 0.8, 0.0), 1e-6));
    assert_eq!(kind, LIGHT_2D_TYPE_DIRECTIONAL);
    assert_eq!(directional.position_range, [0.0; 4]);
    assert_eq!(directional.spot_angles, [0.0; 4]);
    assert_eq!(directional.shadow_cone, [0.0; 4]);
    assert_eq!(directional.target_layers_lo, [u32::MAX; 4]);
    assert_eq!(directional.target_layers_hi, [u32::MAX; 4]);

    assert_eq!(point.color_intensity, [1.0, 1.0, 1.0, 3.0]);
    assert_eq!(point.direction_type, [0.0, 0.0, 0.0, LIGHT_2D_TYPE_POINT]);
    assert_eq!(point.position_range, [3.0, 4.0, 0.0, 6.0]);
    assert_eq!(
        point.spot_angles,
        [1.5, -1.0, 4.0, 0.75],
        "point light packs falloff, shadow slot, falloff_bands, and dither"
    );
    assert_eq!(
        point.shadow_cone,
        [0.6, 0.3, 0.0, 0.0],
        "point light packs shadow_strength and shadow_softness"
    );
    assert_eq!(point.target_layers_lo, [u32::MAX; 4]);
    assert_eq!(point.target_layers_hi, [u32::MAX; 4]);

    for record in [ambient, directional, point] {
        assert_eq!(record.cookie_axis, [0.0; 4], "a light without a cookie draws none");
        assert_eq!(record.cookie_uv_rect, [0.0; 4]);
    }
}

/// A world of every light kind with [`LightCookies2D`], in which `resident`
/// takes the atlas rect `RECT` and `loading` is not ready.
fn cookie_world(resident: TextureRef, loading: TextureRef) -> World {
    let mut world = World::new();
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<AmbientLight>("AmbientLight");
    world.register_component::<DirectionalLight2D>("DirectionalLight2D");
    world.register_component::<PointLight2D>("PointLight2D");
    world.register_component::<SpotLight2D>("SpotLight2D");
    let mut cookies = LightCookies2D::new();
    cookies.resolved.insert(resident, Ok(RECT));
    cookies
        .resolved
        .insert(loading, Err(acacia_render::CookieAtlasError::NotReady));
    world.insert_resource(cookies);
    world
}

const RECT: [f32; 4] = [0.25, 0.5, 0.125, 0.0625];

fn cookie_texture(bits: u64) -> TextureRef {
    acacia_core::engine::texture_ref_from_parts(acacia_core::engine::TextureRefParts::RuntimeTexture(bits))
}

#[test]
fn a_light_with_a_resident_cookie_uploads_its_radius_square_turned_with_the_node() {
    let resident = cookie_texture(1);
    let mut world = cookie_world(resident, cookie_texture(2));
    let place = |world: &mut World, transform: WorldTransform2D, light: PointLight2D| {
        let entity = world.spawn();
        world.add_component(entity, transform);
        world.add_component(entity, light);
    };
    let light = PointLight2D::default().with_radius(4.0).unwrap().with_cookie(resident);
    place(
        &mut world,
        acacia_ecs::engine::world_transform_2d(Vec2::new(3.0, 4.0), 0.0, Vec2::ONE),
        light.clone(),
    );
    place(
        &mut world,
        acacia_ecs::engine::world_transform_2d(Vec2::ZERO, std::f32::consts::FRAC_PI_2, Vec2::new(3.0, 0.5)),
        light,
    );
    let spot = world.spawn();
    let parent = acacia_ecs::engine::world_transform_2d(Vec2::new(2.0, -3.0), std::f32::consts::FRAC_PI_2, Vec2::ONE);
    let child = Transform2D::identity().with_local_scale(Vector2::new(-2.0, -1.0));
    world.add_component(spot, parent.combined_with_local(&child));
    world.add_component(
        spot,
        SpotLight2D::default().with_radius(2.0).unwrap().with_cookie(resident),
    );

    let records = visible_lights(&world, None);
    assert_eq!(records.len(), 3);
    assert_eq!(
        records[0].cookie_axis,
        [0.125, 0.0, 0.0, 0.0],
        "+X over the side of the 4-unit light's square"
    );
    let axis = |record: &GpuLight2D| {
        assert_eq!(record.cookie_axis[2..], [0.0, 0.0]);
        Vec2::new(record.cookie_axis[0], record.cookie_axis[1])
    };
    assert!(
        axis(&records[1]).abs_diff_eq(Vec2::new(0.0, 0.125), 1e-6),
        "the square turns with the node and ignores its scale: {:?}",
        records[1].cookie_axis
    );
    let aim = Vec2::new(records[2].direction_type[0], records[2].direction_type[1]);
    assert!(
        axis(&records[2]).abs_diff_eq(aim * 0.25, 1e-6),
        "a spot light's square turns with its aim under a mirrored parent: {:?} for {aim}",
        records[2].cookie_axis
    );
    for record in &records {
        assert_eq!(record.cookie_uv_rect, RECT);
    }
}

#[test]
fn a_light_draws_no_cookie_until_its_texture_is_resident() {
    let (resident, loading) = (cookie_texture(1), cookie_texture(2));
    let mut world = cookie_world(resident, loading);
    let place = |world: &mut World, light: PointLight2D| {
        let entity = world.spawn();
        world.add_component(entity, WorldTransform2D::default());
        world.add_component(entity, light);
    };
    place(&mut world, PointLight2D::default());
    place(&mut world, PointLight2D::default().with_cookie(loading));
    place(&mut world, PointLight2D::default().with_cookie(cookie_texture(3)));
    let spot = world.spawn();
    world.add_component(spot, WorldTransform2D::default());
    world.add_component(spot, SpotLight2D::default().with_cookie(loading));
    let ambient = world.spawn();
    world.add_component(ambient, AmbientLight::default());
    let directional = world.spawn();
    world.add_component(directional, WorldTransform2D::default());
    world.add_component(directional, DirectionalLight2D::default());

    let records = visible_lights(&world, None);
    assert_eq!(records.len(), 6);
    for record in &records {
        assert_eq!(record.cookie_axis, [0.0; 4], "{record:?}");
        assert_eq!(record.cookie_uv_rect, [0.0; 4], "{record:?}");
    }

    // A resident cookie draws nothing without the resource that holds it.
    place(&mut world, PointLight2D::default().with_cookie(resident));
    let drawn = visible_lights(&world, None)
        .iter()
        .filter(|record| record.cookie_uv_rect == RECT)
        .count();
    assert_eq!(drawn, 1, "only the light with a resident cookie draws it");
    world.remove_resource::<LightCookies2D>();
    assert!(
        visible_lights(&world, None)
            .iter()
            .all(|record| record.cookie_uv_rect == [0.0; 4])
    );
}

#[test]
fn non_casting_point_light_uploads_disabled_shadow_slot() {
    let mut world = World::new();
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<AmbientLight>("AmbientLight");
    world.register_component::<DirectionalLight2D>("DirectionalLight2D");
    world.register_component::<PointLight2D>("PointLight2D");
    world.register_component::<SpotLight2D>("SpotLight2D");
    let entity = world.spawn();
    world.add_component(entity, WorldTransform2D::default());
    world.add_component(entity, PointLight2D::default().with_casts_shadows(false));
    let mut frame = ShadowPreparedFrame::default();
    frame.light_entities.push(entity);
    frame.light_kinds.push(ShadowLightKind::Point);
    world.insert_resource(frame);

    let records = visible_lights(&world, None);
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].spot_angles[1], -1.0);
}

#[test]
fn prepare_lights_2d_no_op_without_gpu() {
    let mut world = World::new();
    prepare_lights_2d(&mut world, None);
    assert!(world.get_resource::<GpuDevice>().is_none());
    assert!(world.get_resource::<LightBuffer2D>().is_none());
}

// -- point-light intersection tests (pure math, no GPU) ------------------

fn make_viewport(min_x: f32, min_y: f32, max_x: f32, max_y: f32) -> LightViewport2D {
    LightViewport2D {
        world_rect: [min_x, min_y, max_x, max_y],
        ..Default::default()
    }
}

#[test]
fn point_light_inside_viewport_passes() {
    let vp = make_viewport(-5.0, -5.0, 5.0, 5.0);
    assert!(point_light_intersects_viewport(0.0, 0.0, 1.0, &vp));
}

#[test]
fn point_light_center_on_edge_passes() {
    let vp = make_viewport(-5.0, -5.0, 5.0, 5.0);
    assert!(point_light_intersects_viewport(5.0, 0.0, 0.5, &vp));
}

#[test]
fn point_light_touching_corner_passes() {
    let vp = make_viewport(0.0, 0.0, 10.0, 10.0);
    let r = 2.0_f32.sqrt() - 0.001;
    assert!(point_light_intersects_viewport(-1.0, -1.0, r + 0.01, &vp));
}

#[test]
fn point_light_far_away_fails() {
    let vp = make_viewport(-5.0, -5.0, 5.0, 5.0);
    assert!(!point_light_intersects_viewport(100.0, 100.0, 1.0, &vp));
}

#[test]
fn point_light_just_outside_edge_fails() {
    let vp = make_viewport(-5.0, -5.0, 5.0, 5.0);
    assert!(!point_light_intersects_viewport(6.0, 0.0, 0.5, &vp));
}

#[test]
fn spot_light_uploads_aimed_by_world_rotation_ignoring_negative_scale() {
    let mut world = World::new();
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<AmbientLight>("AmbientLight");
    world.register_component::<DirectionalLight2D>("DirectionalLight2D");
    world.register_component::<PointLight2D>("PointLight2D");
    world.register_component::<SpotLight2D>("SpotLight2D");

    let entity = world.spawn();
    let parent = acacia_ecs::engine::world_transform_2d(Vec2::new(2.0, -3.0), std::f32::consts::FRAC_PI_2, Vec2::ONE);
    let child = Transform2D::identity().with_local_scale(Vector2::new(-2.0, -1.0));
    world.add_component(entity, parent.combined_with_local(&child));
    world.add_component(
        entity,
        SpotLight2D::default()
            .with_intensity(2.5)
            .and_then(|l| l.with_radius(8.0))
            .and_then(|l| l.with_falloff(1.5))
            .and_then(|l| l.with_outer_angle(0.75))
            .and_then(|l| l.with_inner_angle(0.25))
            .map(|l| l.with_falloff_bands(3))
            .and_then(|l| l.with_dither(0.5))
            .and_then(|l| l.with_shadow_strength(0.6))
            .and_then(|l| l.with_shadow_softness(0.3))
            .unwrap(),
    );
    let mut frame = ShadowPreparedFrame::default();
    frame.light_entities.push(entity);
    frame.light_kinds.push(ShadowLightKind::Spot);
    world.insert_resource(frame);

    let records = visible_lights(&world, None);
    assert_eq!(records.len(), 1, "SpotLight2D must upload into LightBuffer2D");
    let spot = records[0];
    assert_eq!(spot.position_range, [2.0, -3.0, 0.0, 8.0]);
    assert!(
        Vec2::new(spot.direction_type[0], spot.direction_type[1]).abs_diff_eq(Vec2::Y, 1e-6),
        "rotated parent + negatively-scaled child must aim along +Y: {:?}",
        spot.direction_type
    );
    assert_eq!(spot.direction_type[3], LIGHT_2D_TYPE_SPOT);
    assert_eq!(spot.spot_angles, [1.5, 0.0, 3.0, 0.5]);
    assert_eq!(spot.shadow_cone, [0.6, 0.3, 0.25_f32.cos(), 0.75_f32.cos()]);
    assert_eq!(spot.target_layers_lo, [u32::MAX; 4]);
    assert_eq!(spot.target_layers_hi, [u32::MAX; 4]);
}

#[test]
fn target_sort_layers_upload_exact_256_bit_masks_for_all_light_kinds() {
    let mut world = World::new();
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<AmbientLight>("AmbientLight");
    world.register_component::<DirectionalLight2D>("DirectionalLight2D");
    world.register_component::<PointLight2D>("PointLight2D");
    world.register_component::<SpotLight2D>("SpotLight2D");

    let e_amb = world.spawn();
    world.add_component(
        e_amb,
        AmbientLight::default().with_target_sort_layers(vec![SortLayer::new(0), SortLayer::new(128)]),
    );
    let e_dir = world.spawn();
    world.add_component(e_dir, WorldTransform2D::default());
    world.add_component(
        e_dir,
        DirectionalLight2D::default().with_target_sort_layers(vec![SortLayer::new(31), SortLayer::new(32)]),
    );
    let e_pt = world.spawn();
    world.add_component(e_pt, WorldTransform2D::default());
    world.add_component(
        e_pt,
        PointLight2D::default().with_target_sort_layers(vec![SortLayer::new(3), SortLayer::new(255)]),
    );
    let e_sp = world.spawn();
    world.add_component(e_sp, WorldTransform2D::default());
    world.add_component(
        e_sp,
        SpotLight2D::default().with_target_sort_layers(vec![SortLayer::new(127), SortLayer::new(200)]),
    );

    let records = visible_lights(&world, None);
    assert_eq!(records.len(), 4);
    assert_eq!(records[0].target_layers_lo, [1, 0, 0, 0]);
    assert_eq!(records[0].target_layers_hi, [1, 0, 0, 0]);
    assert_eq!(records[1].target_layers_lo, [1 << 31, 1, 0, 0]);
    assert_eq!(records[1].target_layers_hi, [0, 0, 0, 0]);
    assert_eq!(records[2].target_layers_lo, [1 << 3, 0, 0, 0]);
    assert_eq!(records[2].target_layers_hi, [0, 0, 0, 1 << 31]);
    assert_eq!(records[3].target_layers_lo, [0, 0, 0, 1 << 31]);
    assert_eq!(records[3].target_layers_hi, [0, 0, 1 << 8, 0]);
}
