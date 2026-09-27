use super::CollisionFilter;

#[kani::proof]
fn contact_symmetry() {
    let a = CollisionFilter {
        membership: kani::any(),
        mask: kani::any(),
    };
    let b = CollisionFilter {
        membership: kani::any(),
        mask: kani::any(),
    };
    assert_eq!(a.allows(b), b.allows(a));
    let query_mask = kani::any();
    let other_mask = CollisionFilter {
        mask: kani::any(),
        ..a
    };
    assert_eq!(
        a.matches_query(query_mask),
        other_mask.matches_query(query_mask)
    );
}
