use super::*;

/// The position of each collected sprite, in draw order.
fn drawn(world: &World) -> Vec<Vec2> {
    collect_sprites(world)
        .sprites
        .iter()
        .map(|sprite| {
            Vec2::new(
                sprite.instance.affine2_row0[2],
                sprite.instance.affine2_row1[2],
            )
        })
        .collect()
}

fn spawn_sorted<M: acacia_ecs::Component>(
    world: &mut World,
    sprite: &Handle<Sprite>,
    (layer, order): (u8, i16),
    position: Vec2,
    marker: M,
) {
    let entity = world.spawn();
    world.add_component(
        entity,
        SpriteRenderer::new(sprite.clone())
            .with_sort_layer(layer)
            .with_order(order),
    );
    world.add_component(entity, make_global(position));
    world.add_component(entity, marker);
}

#[test]
fn ysort_orders_sprites_less_than_a_unit_apart() {
    let mut world = world_with_camera((800, 600));
    let sprite = loaded_sprite(loaded_atlas());
    // Spawned front first, so an entity tie-break would draw it first.
    spawn_sorted(&mut world, &sprite, (0, 0), Vec2::new(0.0, 0.2), YSort);
    spawn_sorted(&mut world, &sprite, (0, 0), Vec2::new(0.0, 0.7), YSort);

    // +Y up: the lower sprite stands in front, so it draws last.
    assert_eq!(drawn(&world), [Vec2::new(0.0, 0.7), Vec2::new(0.0, 0.2)]);
}

#[test]
fn ysort_breaks_ties_only_after_layer_and_order() {
    let mut world = world_with_camera((800, 600));
    let sprite = loaded_sprite(loaded_atlas());
    spawn_sorted(&mut world, &sprite, (0, 1), Vec2::new(0.0, 2.0), YSort);
    spawn_sorted(&mut world, &sprite, (0, 0), Vec2::new(0.0, -2.0), YSort);
    spawn_sorted(&mut world, &sprite, (1, -5), Vec2::new(0.0, 2.5), YSort);
    spawn_sorted(&mut world, &sprite, (0, 1), Vec2::new(0.0, 1.5), YSort);

    // The lowest sprite stays under the higher order, and the highest
    // sprite stays over the lower layer; Y orders only within an order.
    let ys: Vec<f32> = drawn(&world).iter().map(|position| position.y).collect();
    assert_eq!(ys, [-2.0, 2.0, 1.5, 2.5]);
}

#[test]
fn isometric_sort_orders_by_the_projection_at_full_precision() {
    let mut world = world_with_camera((800, 600));
    world.insert_resource(crate::sort::IsometricProjection::from_angle_degrees(30.0));
    let sprite = loaded_sprite(loaded_atlas());
    // At 30 degrees (0, 2) projects to 1.0 and (2, 0) to about 1.73, so
    // (2, 0) is farther back and draws first.
    spawn_sorted(
        &mut world,
        &sprite,
        (0, 0),
        Vec2::new(0.0, 2.0),
        IsometricSort,
    );
    spawn_sorted(
        &mut world,
        &sprite,
        (0, 0),
        Vec2::new(2.0, 0.0),
        IsometricSort,
    );

    assert_eq!(drawn(&world), [Vec2::new(2.0, 0.0), Vec2::new(0.0, 2.0)]);
}
