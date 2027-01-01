#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use super::*;
#[cfg(all(feature = "dimension-3d", feature = "dimension-2d"))]
use acacia_ecs::Transform2D;
#[cfg(feature = "dimension-3d")]
use acacia_ecs::Transform3D;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_ecs::World;

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
const COMPONENT_CATEGORY: u32 = 0;
#[cfg(feature = "dimension-3d")]
const TRANSFORM_3D_KIND: u32 = 33;
#[cfg(all(feature = "dimension-3d", feature = "dimension-2d"))]
const TRANSFORM_2D_KIND: u32 = 53;
#[cfg(feature = "dimension-3d")]
const ZONE_3D_KIND: u32 = 71;
#[cfg(feature = "dimension-2d")]
const ZONE_2D_KIND: u32 = 72;

#[cfg(all(feature = "dimension-3d", feature = "dimension-2d"))]
#[test]
fn generated_probe_splits_transform_3d_and_transform_2d() {
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform3D");
    world.register_component::<Transform2D>("Transform2D");

    let three_d = world.spawn();
    world.add_component(three_d, Transform3D::identity());

    let two_d = world.spawn();
    world.add_component(two_d, Transform2D::identity());

    let bare = world.spawn();

    assert_eq!(managed_component_exists(&world, three_d, TRANSFORM_3D_KIND), Some(true));
    assert_eq!(
        managed_component_exists(&world, three_d, TRANSFORM_2D_KIND),
        Some(false)
    );
    assert_eq!(managed_component_exists(&world, two_d, TRANSFORM_2D_KIND), Some(true));
    assert_eq!(managed_component_exists(&world, two_d, TRANSFORM_3D_KIND), Some(false));
    assert_eq!(managed_component_exists(&world, bare, TRANSFORM_3D_KIND), Some(false));
    assert_eq!(managed_component_exists(&world, bare, TRANSFORM_2D_KIND), Some(false));
}

#[cfg(feature = "dimension-3d")]
#[test]
fn generated_component_category_counts_transform() {
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform3D");

    let entity = world.spawn();
    world.add_component(entity, Transform3D::identity());

    assert_eq!(managed_component_count(&world, entity, COMPONENT_CATEGORY), Some(1));
    assert_eq!(
        managed_component_at(&world, entity, COMPONENT_CATEGORY, 0),
        Some(TRANSFORM_3D_KIND)
    );
}

#[cfg(feature = "dimension-2d")]
#[test]
fn a_2d_zone_is_a_managed_component() {
    let mut world = World::new();
    world.register_component::<acacia_zone::Zone2D>("Zone2D");

    let zone = world.spawn();
    world.add_component(zone, acacia_zone::Zone2D::default());
    let bare = world.spawn();

    assert_eq!(managed_component_exists(&world, zone, ZONE_2D_KIND), Some(true));
    assert_eq!(managed_component_exists(&world, bare, ZONE_2D_KIND), Some(false));
    assert_eq!(
        managed_component_first(&world, zone, COMPONENT_CATEGORY),
        Some(ZONE_2D_KIND)
    );
}

#[cfg(feature = "dimension-3d")]
#[test]
fn a_zone_is_a_managed_component() {
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform3D");
    world.register_component::<acacia_zone::Zone3D>("Zone3D");

    let zone = world.spawn();
    world.add_component(zone, Transform3D::identity());
    world.add_component(zone, acacia_zone::Zone3D::default());
    let bare = world.spawn();

    assert_eq!(managed_component_exists(&world, zone, ZONE_3D_KIND), Some(true));
    assert_eq!(managed_component_exists(&world, bare, ZONE_3D_KIND), Some(false));
    assert_eq!(managed_component_count(&world, zone, COMPONENT_CATEGORY), Some(2));
    assert_eq!(
        managed_component_at(&world, zone, COMPONENT_CATEGORY, 1),
        Some(ZONE_3D_KIND)
    );
}

#[cfg(feature = "dimension-3d")]
mod enable;

#[test]
fn managed_component_kind_in_category_classifies_every_category() {
    use super::managed_component_kind_in_category;

    for (kind, category, expected) in [
        (0, 0, true),
        (3, 0, true),
        (4, 0, false),
        (9, 0, false),
        (10, 0, true),
        (21, 0, true),
        (22, 0, false),
        (26, 0, false),
        (27, 0, true),
        (43, 0, true),
        (44, 0, false),
        (47, 0, false),
        (48, 0, true),
        (49, 0, false),
        (52, 0, false),
        (53, 0, true),
        (59, 0, true),
        (60, 0, false),
        (61, 0, true),
        (82, 0, true),
        (83, 0, true),
        (84, 0, true),
        (85, 0, true),
        (86, 0, true),
        (97, 0, true),
        (98, 0, true),
        (99, 0, true),
        (100, 0, true),
        (101, 0, true),
        (102, 0, false),
        (16, 1, true),
        (32, 1, true),
        (97, 1, true),
        (31, 1, false),
        (32, 2, true),
        (97, 2, false),
        (31, 2, false),
        (30, 3, true),
        (97, 3, true),
        (32, 3, false),
        (59, 4, true),
        (67, 4, true),
        (66, 4, false),
        (31, 5, true),
        (66, 5, true),
        (67, 5, false),
        (0, 6, false),
    ] {
        assert_eq!(
            managed_component_kind_in_category(kind, category),
            expected,
            "kind={kind}, category={category}"
        );
    }
}
