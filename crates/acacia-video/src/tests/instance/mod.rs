use super::*;

#[test]
fn an_authored_identity_ignores_where_the_element_sits() {
    let entity = Entity::new(1, 0);
    assert_eq!(
        VideoSurfaceId::authored(entity, "intro"),
        VideoSurfaceId::authored(entity, "intro"),
    );
    assert_ne!(
        VideoSurfaceId::authored(entity, "intro"),
        VideoSurfaceId::authored(entity, "outro"),
    );
    assert!(VideoSurfaceId::authored(entity, "intro").is_stable());
}

#[test]
fn a_positional_identity_moves_with_the_index() {
    let entity = Entity::new(1, 0);
    assert_eq!(
        VideoSurfaceId::positional(entity, 3),
        VideoSurfaceId::positional(entity, 3),
    );
    assert_ne!(
        VideoSurfaceId::positional(entity, 3),
        VideoSurfaceId::positional(entity, 4),
    );
    assert!(!VideoSurfaceId::positional(entity, 3).is_stable());
}

#[test]
fn the_two_identity_kinds_never_collide() {
    let entity = Entity::new(1, 0);
    assert_ne!(
        VideoSurfaceId::authored(entity, "7"),
        VideoSurfaceId::positional(entity, 7),
    );
}

#[test]
fn surfaces_on_different_canvases_stay_distinct() {
    assert_ne!(
        VideoSurfaceId::authored(Entity::new(1, 0), "intro"),
        VideoSurfaceId::authored(Entity::new(2, 0), "intro"),
    );
    assert_eq!(
        VideoSurfaceId::authored(Entity::new(2, 0), "intro").entity(),
        Entity::new(2, 0),
    );
}

#[test]
fn a_token_names_exactly_what_the_identity_names() {
    let entity = Entity::new(1, 0);
    assert_eq!(
        VideoSurfaceId::authored(entity, "intro").token(),
        VideoSurfaceId::authored(entity, "intro").token(),
    );
    assert_ne!(
        VideoSurfaceId::authored(entity, "intro").token(),
        VideoSurfaceId::authored(entity, "outro").token(),
    );
    assert_ne!(
        VideoSurfaceId::authored(entity, "intro").token(),
        VideoSurfaceId::authored(Entity::new(2, 0), "intro").token(),
    );
    assert_ne!(
        VideoSurfaceId::authored(entity, "7").token(),
        VideoSurfaceId::positional(entity, 7).token(),
        "the tag is what keeps an id from colliding with the position it spells",
    );
    assert_ne!(
        VideoSurfaceId::authored(entity, "intro").token(),
        VideoSurfaceToken::NONE
    );
}

/// A game may store a token, so changing how one is derived breaks saved data.
/// These values are the contract; a diff here is a deliberate break, never a
/// refactor.
#[test]
fn tokens_are_the_same_values_on_every_run() {
    let entity = Entity::new(1, 0);
    assert_eq!(
        VideoSurfaceId::authored(entity, "intro").token().get(),
        0xf564_7eb2_33b5_416b,
    );
    assert_eq!(
        VideoSurfaceId::positional(entity, 3).token().get(),
        0x6607_d771_bad9_aca1,
    );
}
