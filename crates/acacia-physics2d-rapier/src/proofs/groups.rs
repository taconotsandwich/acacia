use super::*;

#[kani::proof]
fn contact_group_mapping() {
    let a = acacia_ecs::CollisionFilter {
        membership: kani::any(),
        mask: kani::any(),
    };
    let b = acacia_ecs::CollisionFilter {
        membership: kani::any(),
        mask: kani::any(),
    };
    let left = compute_interaction_groups(Some(&ColliderProps2D {
        filter: a,
        ..Default::default()
    }));
    let right = compute_interaction_groups(Some(&ColliderProps2D {
        filter: b,
        ..Default::default()
    }));
    assert_eq!(left.memberships.bits(), a.membership);
    assert_eq!(left.filter.bits(), a.mask);
    assert_eq!(left.test(right), a.allows(b));
    let default = compute_interaction_groups(None);
    assert_eq!(default.memberships.bits(), 1);
    assert_eq!(default.filter.bits(), u32::MAX);
    kani::cover!(true, "proof input is reachable");
}
