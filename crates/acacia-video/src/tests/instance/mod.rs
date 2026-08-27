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
