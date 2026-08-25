#[cfg(feature = "std")]
#[test]
fn set_fresh_id_seed_is_accepted_with_std() {
    crate::set_fresh_id_seed([0; 16]);
}
