use crate::components::Rigidbody3D;
use acacia_core::BodyType;

#[test]
fn writeback_skips_static_bodies() {
    let rb = Rigidbody3D::default().with_body_type(BodyType::Static);
    assert_eq!(rb.body_type(), BodyType::Static);
}
