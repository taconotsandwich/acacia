use super::*;

#[test]
fn ies_rgba8_round_trip_preserves_16_bit_precision_and_ranges() {
    let values: Vec<f32> = (0..IES_THETA_SAMPLES)
        .map(|i| i as f32 / (IES_THETA_SAMPLES - 1) as f32)
        .collect();
    let table = IesTable {
        theta_samples: IES_THETA_SAMPLES,
        phi_samples: 1,
        theta_min_deg: 0.0,
        theta_max_deg: 90.0,
        phi_min_deg: 0.0,
        phi_max_deg: 0.0,
        symmetry: IesSymmetry::Axial,
        values: values.clone(),
    };

    let (width, height, rgba) = encode_ies_rgba8(&table).unwrap();
    assert_eq!(width, IES_THETA_SAMPLES);
    assert_eq!(height, 2);
    assert_eq!(&rgba[0..4], &IES_TEXTURE_MAGIC);

    // Check 16-bit split across R (high byte) and G (low byte) for a mid value.
    let mid = IES_THETA_SAMPLES as usize / 2;
    let data_offset = (width as usize + mid) * 4;
    let q = u16::from_be_bytes([rgba[data_offset], rgba[data_offset + 1]]);
    let expected_q = (values[mid] * 65_535.0).round() as u16;
    assert_eq!(q, expected_q);
    assert_eq!(rgba[data_offset + 2], 0);
    assert_eq!(rgba[data_offset + 3], 255);

    let decoded = decode_ies_rgba8(width, height, &rgba).unwrap();
    assert_eq!(decoded.theta_samples, table.theta_samples);
    assert_eq!(decoded.phi_samples, table.phi_samples);
    assert_eq!(decoded.theta_min_deg, 0.0);
    assert_eq!(decoded.theta_max_deg, 90.0);
    assert_eq!(decoded.phi_min_deg, 0.0);
    assert_eq!(decoded.phi_max_deg, 0.0);
    assert_eq!(decoded.symmetry, IesSymmetry::Axial);
    for (a, b) in decoded.values.iter().zip(table.values.iter()) {
        assert!((a - b).abs() <= 1.0 / 65_535.0 + 1e-7, "{a} vs {b}");
    }
}

#[test]
fn ies_rgba8_decode_rejects_corrupt_header_and_sizes() {
    let table = IesTable {
        theta_samples: 8,
        phi_samples: 2,
        theta_min_deg: 5.0,
        theta_max_deg: 175.0,
        phi_min_deg: 0.0,
        phi_max_deg: 360.0,
        symmetry: IesSymmetry::Full,
        values: vec![0.5; 16],
    };
    let (width, height, rgba) = encode_ies_rgba8(&table).unwrap();

    assert_eq!(
        decode_ies_rgba8(4, height, &vec![0; 4 * height as usize * 4]),
        Err(IesEncodingError::InvalidDimensions)
    );
    assert_eq!(
        decode_ies_rgba8(width, 1, &vec![0; width as usize * 4]),
        Err(IesEncodingError::InvalidDimensions)
    );
    assert_eq!(
        decode_ies_rgba8(width, height, &rgba[..rgba.len() - 4]),
        Err(IesEncodingError::InvalidByteLength)
    );

    let mut bad_magic = rgba.clone();
    bad_magic[0] = b'X';
    assert_eq!(
        decode_ies_rgba8(width, height, &bad_magic),
        Err(IesEncodingError::InvalidMagic)
    );

    let mut bad_version = rgba.clone();
    bad_version[4] = 1;
    assert_eq!(
        decode_ies_rgba8(width, height, &bad_version),
        Err(IesEncodingError::UnsupportedVersion(1))
    );

    let mut bad_sym = rgba.clone();
    bad_sym[5] = 9;
    assert_eq!(
        decode_ies_rgba8(width, height, &bad_sym),
        Err(IesEncodingError::InvalidSymmetry(9))
    );

    let mut bad_range = rgba;
    bad_range[8..12].copy_from_slice(&190.0_f32.to_le_bytes());
    assert_eq!(
        decode_ies_rgba8(width, height, &bad_range),
        Err(IesEncodingError::InvalidAngleRange)
    );
}
