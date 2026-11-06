use super::*;
#[test]
fn collision_filters_require_mutual_agreement() {
    let player = CollisionFilter {
        membership: 1,
        mask: 2,
    };
    let enemy = CollisionFilter {
        membership: 2,
        mask: 1,
    };
    assert!(player.allows(enemy));
    assert!(!player.allows(CollisionFilter { mask: 0, ..enemy }));
    assert!(
        !CollisionFilter {
            membership: 0,
            ..player
        }
        .allows(enemy)
    );
    assert!(enemy.matches_query(2));
    assert!(!enemy.matches_query(1));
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
