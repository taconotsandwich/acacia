use super::*;

#[test]
fn setters_keep_what_they_accept() {
    let link = OffMeshLink::default()
        .with_start(Vector3::UNIT_X)
        .and_then(|link| link.with_end(Vector3::UNIT_Z))
        .and_then(|link| link.with_width(1.5))
        .unwrap()
        .with_bidirectional(true)
        .with_area(NavAreaId::WALKABLE)
        .with_tag("ladder".to_string());

    assert_eq!(link.start(), Vector3::UNIT_X);
    assert_eq!(link.end(), Vector3::UNIT_Z);
    assert_eq!(link.width(), 1.5);
    assert!(link.bidirectional());
    assert_eq!(link.area(), NavAreaId::WALKABLE);
    assert_eq!(link.tag(), "ladder");
}

#[test]
fn setters_refuse_and_keep_the_value_they_had() {
    let mut link = OffMeshLink::default();
    let broken = Vector3::new(f32::NAN, 0.0, 0.0);

    assert_eq!(link.set_start(broken), Err(OffMeshLinkError::NotFinite("start")));
    assert_eq!(link.set_end(broken), Err(OffMeshLinkError::NotFinite("end")));
    for width in [0.0, -1.0, f32::INFINITY] {
        assert_eq!(link.set_width(width), Err(OffMeshLinkError::InvalidWidth(width)));
    }
    assert_eq!(link, OffMeshLink::default());
}
