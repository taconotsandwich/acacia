use super::*;

#[test]
fn physics_query_default() {
    let q = PhysicsQueryFilter2D::default();
    assert!(q.layers.is_none());
    assert_eq!(q.trigger_mode, QueryTriggerMode2D::UseGlobal);
    assert!(q.ignore.is_none());
}

#[test]
fn trigger_mode_default_is_use_global() {
    assert_eq!(QueryTriggerMode2D::default(), QueryTriggerMode2D::UseGlobal);
}
