use super::*;

#[kani::proof]
#[kani::unwind(9)]
fn query_membership_predicate() {
    let filter = acacia_ecs::CollisionFilter {
        membership: kani::any(),
        mask: kani::any(),
    };
    let mask: u32 = kani::any();
    let query = mask;
    let groups = InteractionGroups::new(
        Group::from_bits_retain(filter.membership),
        Group::from_bits_retain(filter.mask),
        InteractionTestMode::And,
    );
    let collider = ColliderBuilder::ball(1.0).collision_groups(groups).build();
    let predicate = RapierBackend3D::query_membership_predicate(query);
    assert_eq!(
        predicate(ColliderHandle::invalid(), &collider),
        filter.matches_query(query)
    );
    kani::cover!(true, "proof input is reachable");
}
