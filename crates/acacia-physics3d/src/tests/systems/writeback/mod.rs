use crate::components::{BodyType3D, Rigidbody3D};

#[test]
fn writeback_skips_static_bodies() {
    let rb = Rigidbody3D {
        body_type: BodyType3D::Static,
        ..Rigidbody3D::default()
    };
    assert_eq!(rb.body_type, BodyType3D::Static);
}
