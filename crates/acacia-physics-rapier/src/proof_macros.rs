//! Reusable Kani formal verification proof bodies for Rapier backends.

/// Emit the `contact_group_mapping` Kani proof verifying bit-exact group/mask
/// mapping and `InteractionTestMode::And` equivalence with `CollisionFilter::allows`.
#[macro_export]
macro_rules! define_rapier_group_proofs {
    ($collider_ty:ty, $fn_name:ident) => {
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
            let mut left_collider = <$collider_ty>::default();
            left_collider.set_filter(a);
            let mut right_collider = <$collider_ty>::default();
            right_collider.set_filter(b);
            let left = $fn_name(Some(&left_collider));
            let right = $fn_name(Some(&right_collider));
            assert_eq!(left.memberships.bits(), a.membership);
            assert_eq!(left.filter.bits(), a.mask);
            assert_eq!(left.test(right), a.allows(b));
            let default = $fn_name(None);
            assert_eq!(default.memberships.bits(), 1);
            assert_eq!(default.filter.bits(), u32::MAX);
            kani::cover!(true, "proof input is reachable");
        }
    };
}

/// Emit the `query_membership_predicate` Kani proof verifying query layer bitmask semantics.
#[macro_export]
macro_rules! define_rapier_query_proof {
    ($backend_ty:ty, $make_query:expr, $expected_mask:expr) => {
        #[kani::proof]
        #[kani::unwind(9)]
        fn query_membership_predicate() {
            let filter = acacia_ecs::CollisionFilter {
                membership: kani::any(),
                mask: kani::any(),
            };
            let mask: u32 = kani::any();
            let query = ($make_query)(mask);
            let groups = InteractionGroups::new(
                Group::from_bits_retain(filter.membership),
                Group::from_bits_retain(filter.mask),
                InteractionTestMode::And,
            );
            let collider = ColliderBuilder::ball(1.0).collision_groups(groups).build();
            let predicate = <$backend_ty>::query_membership_predicate(query);
            assert_eq!(
                predicate(ColliderHandle::invalid(), &collider),
                acacia_ecs::engine::collision_filter_matches_query(filter, ($expected_mask)(&query))
            );
            kani::cover!(true, "proof input is reachable");
        }
    };
}
