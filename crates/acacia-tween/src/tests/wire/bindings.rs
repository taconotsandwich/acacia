
use super::*;
#[test]
fn indexed_binding_resolves_a_symbolic_source_inside_channel_targets() {
    let source = crate::TweenTarget::<glam::Vec3>::named("position").unwrap();
    let clip = TweenClip::to(
        crate::TweenTarget::axis(source, crate::TweenAxis::X).unwrap(),
        1.,
        1.,
        Default::default(),
    )
    .unwrap();
    let mut bytes = b"ATB1".to_vec();
    bytes.extend(1u32.to_le_bytes());
    bytes.extend(0u32.to_le_bytes());
    bytes.extend(0u32.to_le_bytes());
    bytes.push(2);
    bytes.push(0);
    bytes.extend((1u64 << 32).to_le_bytes());
    bytes.push(1);
    assert!(decode(&bytes, &clip).is_ok());
    bytes[16] = 0;
    assert!(matches!(
        decode(&bytes, &clip),
        Err(TweenError::TypeMismatch)
    ));
}

#[test]
fn bounded_transport_rejects_truncation_wrong_indices_and_trailing_bytes() {
    let clip = TweenClip::to(
        crate::TweenTarget::<f32>::named("x").unwrap(),
        1.,
        1.,
        Default::default(),
    )
    .unwrap();
    let mut bytes = b"ATB1".to_vec();
    bytes.extend(1u32.to_le_bytes());
    bytes.extend(0u32.to_le_bytes());
    bytes.extend(0u32.to_le_bytes());
    bytes.push(0); // index, scalar kind
    bytes.push(0);
    bytes.extend((1u64 << 32).to_le_bytes());
    bytes.push(2); // local rotation 2d
    assert!(decode(&bytes, &clip).is_ok());
    for length in 4..bytes.len() {
        assert!(decode(&bytes[..length], &clip).is_err());
    }
    let mut invalid = bytes.clone();
    invalid[12] = 4;
    assert!(decode(&invalid, &clip).is_err());
    let mut invalid = bytes.clone();
    invalid[16] = 2;
    assert!(matches!(
        decode(&invalid, &clip),
        Err(TweenError::TypeMismatch)
    ));
    bytes.push(0);
    assert!(decode(&bytes, &clip).is_err());
}
