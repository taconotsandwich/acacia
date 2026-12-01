use super::AssetState;

#[test]
fn discriminants_and_from_u8_round_trip() {
    let states = [
        AssetState::NotLoaded,
        AssetState::Loading,
        AssetState::Loaded,
        AssetState::Failed,
        AssetState::Missing,
    ];
    for (expected, state) in states.into_iter().enumerate() {
        assert_eq!(state as u8, expected as u8);
        assert_eq!(AssetState::from_u8(expected as u8), state);
    }
    assert_eq!(AssetState::from_u8(99), AssetState::NotLoaded);
}
