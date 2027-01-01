use super::*;
#[test]
fn indexed_binding_resolves_a_symbolic_source_inside_channel_targets() {
    let source = crate::TweenTarget::<acacia_core::Vector3>::named("position").unwrap();
    let clip = TweenClip::to(
        crate::TweenTarget::axis(source, crate::TweenAxis::X).unwrap(),
        1.,
        1.,
        Default::default(),
    )
    .unwrap();
    let mut bytes = crate::wire::bindings::TWEEN_BINDING_MAGIC.to_vec();
    bytes.extend(1u32.to_le_bytes());
    bytes.extend(0u32.to_le_bytes());
    bytes.extend(0u32.to_le_bytes());
    bytes.push(4);
    bytes.push(0);
    bytes.extend((1u64 << 32).to_le_bytes());
    bytes.push(1);
    assert!(decode(&bytes, &clip).is_ok());
    bytes[16] = 0;
    assert!(matches!(decode(&bytes, &clip), Err(TweenError::TypeMismatch)));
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
    let mut bytes = crate::wire::bindings::TWEEN_BINDING_MAGIC.to_vec();
    bytes.extend(1u32.to_le_bytes());
    bytes.extend(0u32.to_le_bytes());
    bytes.extend(0u32.to_le_bytes());
    bytes.push(2); // index, Float ValueShape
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
    invalid[16] = 3;
    assert!(matches!(decode(&invalid, &clip), Err(TweenError::TypeMismatch)));
    bytes.push(0);
    assert!(decode(&bytes, &clip).is_err());
}

#[test]
fn retired_ui_adapter_tags_are_rejected_while_surviving_adapter_tags_decode() {
    let clip = TweenClip::to(
        crate::TweenTarget::<f32>::named("value").unwrap(),
        1.,
        1.,
        Default::default(),
    )
    .unwrap();
    let header = || {
        let mut bytes = crate::wire::bindings::TWEEN_BINDING_MAGIC.to_vec();
        bytes.extend(1u32.to_le_bytes());
        bytes.extend(0u32.to_le_bytes());
        bytes.extend(0u32.to_le_bytes());
        bytes.push(2); // ValueShape::Float
        bytes
    };

    // Retired tag 10 (UI property) is rejected as InvalidComposition.
    let mut ui_bytes = header();
    ui_bytes.push(10);
    ui_bytes.extend((1u64 << 32).to_le_bytes());
    ui_bytes.extend(1u64.to_le_bytes());
    ui_bytes.extend(1u32.to_le_bytes());
    ui_bytes.extend(1u32.to_le_bytes());
    assert!(matches!(decode(&ui_bytes, &clip), Err(TweenError::InvalidComposition)));

    // Retired tag 11 (UI material parameter) is rejected as InvalidComposition.
    let mut ui_mat_bytes = header();
    ui_mat_bytes.push(11);
    ui_mat_bytes.extend((1u64 << 32).to_le_bytes());
    ui_mat_bytes.extend(1u64.to_le_bytes());
    ui_mat_bytes.extend(1u32.to_le_bytes());
    ui_mat_bytes.extend(3u32.to_le_bytes());
    ui_mat_bytes.extend(b"mix");
    assert!(matches!(
        decode(&ui_mat_bytes, &clip),
        Err(TweenError::InvalidComposition)
    ));

    // Surviving adapter tags (5..=9) keep decoding.
    let mut audio_volume = header();
    audio_volume.push(5);
    audio_volume.extend(7u32.to_le_bytes());
    assert!(decode(&audio_volume, &clip).is_ok());

    let mut audio_pitch = header();
    audio_pitch.push(6);
    audio_pitch.extend(7u32.to_le_bytes());
    assert!(decode(&audio_pitch, &clip).is_ok());

    let mut camera_fov = header();
    camera_fov.push(7);
    camera_fov.extend((1u64 << 32).to_le_bytes());
    assert!(decode(&camera_fov, &clip).is_ok());

    let mut camera_ortho = header();
    camera_ortho.push(8);
    camera_ortho.extend((1u64 << 32).to_le_bytes());
    assert!(decode(&camera_ortho, &clip).is_ok());

    let mut material = header();
    material.push(9);
    material.extend((1u64 << 32).to_le_bytes());
    material.extend(0x6303_c5bd_e128_05cbu64.to_le_bytes());
    assert!(decode(&material, &clip).is_ok());

    // Tag 9 is the renderer entity and the property key: a payload without
    // the key is truncated, and a parameter name after it is trailing.
    let mut short = header();
    short.push(9);
    short.extend((1u64 << 32).to_le_bytes());
    assert!(decode(&short, &clip).is_err());
    let mut named = material.clone();
    named.extend(9u32.to_le_bytes());
    named.extend(b"roughness");
    assert!(decode(&named, &clip).is_err());
}
