use super::*;
#[test]
fn collision_filters_require_mutual_agreement() {
    let player = CollisionFilter::new(1, 2);
    let enemy = CollisionFilter::new(2, 1);
    assert!(player.allows(enemy));
    assert!(!player.allows(enemy.with_mask(0)));
    assert!(!player.with_membership(0).allows(enemy));
    assert!(enemy.matches_query(PhysicsLayerMask::new(2)));
    assert!(!enemy.matches_query(PhysicsLayerMask::new(1)));
    assert!(CollisionFilter::default().allows(CollisionFilter::default()));
}
#[test]
fn render_physics_and_zone_names_are_independent() {
    let render = RenderLayerNames::from_csv("Default,UI");
    let physics = PhysicsLayerNames::from_csv("Default,Enemy");
    let zone = ZoneLayerNames::from_csv("Default,Water");
    assert_eq!(render.get(1), Some("UI"));
    assert_eq!(physics.get(1), Some("Enemy"));
    assert_eq!(zone.get(1), Some("Water"));
    assert_eq!(zone.index_of("Enemy"), None);
}
#[test]
fn physics_layer_mask_constants_conversions_and_bitwise_ops() {
    assert_eq!(PhysicsLayerMask::NONE.value(), 0);
    assert_eq!(PhysicsLayerMask::DEFAULT.value(), 1);
    assert_eq!(PhysicsLayerMask::ALL.value(), u32::MAX);
    assert_eq!(PhysicsLayerMask::default(), PhysicsLayerMask::NONE);

    let mask = PhysicsLayerMask::new(0b0101);
    assert_eq!(mask.value(), 0b0101);
    assert_eq!(PhysicsLayerMask::from(0b0101), mask);
    assert_eq!(u32::from(mask), 0b0101);

    let other = PhysicsLayerMask::new(0b0011);
    assert_eq!((mask | other).value(), 0b0111);
    assert_eq!((mask & other).value(), 0b0001);
    assert_eq!((!mask).value(), !0b0101);

    let mut acc = mask;
    acc |= other;
    assert_eq!(acc.value(), 0b0111);
    acc &= PhysicsLayerMask::new(0b0110);
    assert_eq!(acc.value(), 0b0110);
}

#[test]
fn a_physics_layer_mask_names_one_layer_in_range() {
    use crate::PhysicsLayerMask;

    assert_eq!(PhysicsLayerMask::get_mask(0), Some(PhysicsLayerMask::DEFAULT));
    assert_eq!(PhysicsLayerMask::get_mask(31), Some(PhysicsLayerMask::new(0x8000_0000)));
    assert_eq!(PhysicsLayerMask::get_mask(32), None);
    assert_eq!(PhysicsLayerMask::get_mask(-1), None);
}

#[test]
fn physics_layers_are_found_by_their_project_names() {
    use crate::PhysicsLayerMask;
    use crate::layers::PhysicsLayerNames;

    let names = PhysicsLayerNames::from_csv("Default,Player,,Enemy");
    assert_eq!(PhysicsLayerMask::name_to_layer(&names, "Enemy"), Some(3));
    assert_eq!(PhysicsLayerMask::name_to_layer(&names, "Nobody"), None);
    assert_eq!(PhysicsLayerMask::layer_to_name(&names, 1).as_deref(), Some("Player"));
    assert_eq!(PhysicsLayerMask::layer_to_name(&names, 2), None);
    assert_eq!(PhysicsLayerMask::layer_to_name(&names, 32), None);
    assert_eq!(PhysicsLayerMask::layer_to_name(&names, -1), None);
    assert_eq!(
        PhysicsLayerMask::names_to_mask(&names, ["Player", "Enemy"]),
        Some(PhysicsLayerMask::new(0b1010))
    );
    assert_eq!(PhysicsLayerMask::names_to_mask(&names, ["Player", "Nobody"]), None);
}
