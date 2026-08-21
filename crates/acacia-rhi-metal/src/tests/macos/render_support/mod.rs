use super::*;

#[test]
fn topology_translation_preserves_strips() {
    assert_eq!(
        primitive_type(PrimitiveTopology::LineStrip),
        MTLPrimitiveType::LineStrip
    );
    assert_eq!(
        primitive_type(PrimitiveTopology::TriangleStrip),
        MTLPrimitiveType::TriangleStrip
    );
}
