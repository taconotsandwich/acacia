use crate::{BVec2, BVec3};

#[test]
fn any_and_all_read_every_flag() {
    assert!(!BVec2::FALSE.any());
    assert!(BVec2::TRUE.all());
    for flags in [BVec2::new(true, false), BVec2::new(false, true)] {
        assert!(flags.any() && !flags.all());
    }
    assert!(!BVec3::FALSE.any());
    assert!(BVec3::TRUE.all());
    for index in 0..3 {
        let mut flags = [false; 3];
        flags[index] = true;
        assert!(BVec3::from_array(flags).any());
        assert!(!BVec3::from_array(flags).all());
        assert!(!BVec3::from_array(flags.map(|flag| !flag)).all());
    }
}
