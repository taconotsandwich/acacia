use super::*;

#[test]
fn skin_influence_arrays_and_layout_match_fields() {
    let influence = SkinInfluence::new(1, 2, 3, 4, 0.5, 0.25, 0.15, 0.1);
    assert_eq!(influence.joints(), [1, 2, 3, 4]);
    assert_eq!(influence.weights(), [0.5, 0.25, 0.15, 0.1]);
    assert_eq!(
        SkinInfluence::from_arrays([1, 2, 3, 4], [0.5, 0.25, 0.15, 0.1]),
        influence
    );
    assert_eq!(core::mem::size_of::<SkinInfluence>(), 24);
}
