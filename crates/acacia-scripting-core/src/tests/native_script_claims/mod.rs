use super::*;

#[test]
fn a_claim_is_readable_by_id_and_nothing_else_is() {
    let mut claims = NativeScriptClaims::new();
    assert!(claims.is_empty());

    claims.insert(
        ScriptTypeId::from_name("my_game::Player"),
        "my_game::Player",
    );

    assert_eq!(claims.len(), 1);
    assert_eq!(
        claims.claimant(ScriptTypeId::from_name("my_game::Player")),
        Some("my_game::Player")
    );
    assert_eq!(
        claims.claimant(ScriptTypeId::from_name("MyGame.Player")),
        None
    );
}
