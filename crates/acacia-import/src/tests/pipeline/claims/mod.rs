use super::*;

fn source(path: &str) -> AssetKey {
    AssetKey::project(path).unwrap()
}

#[test]
fn suppressed_claims_do_not_suppress_their_targets() {
    let sources = [source("a"), source("b"), source("c")];
    let claims = [vec![source("b")], vec![source("c")], Vec::new()];

    assert_eq!(
        retained_claim_roots(
            &sources,
            &claims,
            Path::new("/project"),
            &ImportTarget::default()
        )
        .unwrap(),
        vec![true, false, true]
    );
}

#[test]
fn retained_owner_can_suppress_an_otherwise_cyclic_group() {
    let sources = [source("owner"), source("a"), source("b")];
    let claims = [
        vec![source("a"), source("b")],
        vec![source("b")],
        vec![source("a")],
    ];

    assert_eq!(
        retained_claim_roots(
            &sources,
            &claims,
            Path::new("/project"),
            &ImportTarget::default()
        )
        .unwrap(),
        vec![true, false, false]
    );
}

#[test]
fn unresolved_claim_cycles_and_ambiguous_owners_are_rejected() {
    let cyclic_sources = [source("a"), source("b")];
    let cyclic_claims = [vec![source("b")], vec![source("a")]];
    assert!(
        retained_claim_roots(
            &cyclic_sources,
            &cyclic_claims,
            Path::new("/project"),
            &ImportTarget::default()
        )
        .is_err()
    );

    let ambiguous_sources = [source("a"), source("b"), source("claimed")];
    let ambiguous_claims = [vec![source("claimed")], vec![source("claimed")], Vec::new()];
    assert!(
        retained_claim_roots(
            &ambiguous_sources,
            &ambiguous_claims,
            Path::new("/project"),
            &ImportTarget::default()
        )
        .is_err()
    );
}
