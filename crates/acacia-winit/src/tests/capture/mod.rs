use super::*;

#[test]
fn padded_row_is_256_aligned() {
    assert_eq!(padded_bytes_per_row(1), 256);
    assert_eq!(padded_bytes_per_row(64), 256);
    assert_eq!(padded_bytes_per_row(65), 512);
    assert_eq!(padded_bytes_per_row(256), 1024);
}

#[test]
fn pack_rgba_strips_row_padding() {
    // 2x2 RGBA, padded to a 12-byte stride (real strides are 256-aligned;
    // a small stride keeps the fixture readable).
    let width = 2;
    let height = 2;
    let stride = 12;
    let mut data = vec![0u8; stride * height as usize];
    // row 0
    data[0..8].copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
    // row 1
    data[stride..stride + 8].copy_from_slice(&[9, 10, 11, 12, 13, 14, 15, 16]);

    let out = pack_rgba(
        &data,
        width,
        height,
        stride as u32,
        TextureFormat::Rgba8UnormSrgb,
    )
    .unwrap();
    assert_eq!(
        out,
        vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]
    );
}

#[test]
fn pack_rgba_swizzles_bgra_to_rgba() {
    let width = 1;
    let height = 1;
    let stride = 4;
    // BGRA source pixel: B=10 G=20 R=30 A=40 -> RGBA 30,20,10,40.
    let data = vec![10u8, 20, 30, 40];
    let out = pack_rgba(&data, width, height, stride, TextureFormat::Bgra8UnormSrgb).unwrap();
    assert_eq!(out, vec![30, 20, 10, 40]);
}

#[test]
fn pack_rgba_rejects_unsupported_format() {
    let err = pack_rgba(&[0; 16], 1, 1, 4, TextureFormat::Rgba16Float);
    assert!(matches!(err, Err(CaptureError::UnsupportedFormat(_))));
}

#[test]
fn pack_rgba_rejects_short_buffer() {
    let err = pack_rgba(&[0; 3], 1, 1, 4, TextureFormat::Rgba8Unorm);
    assert!(matches!(err, Err(CaptureError::ShortBuffer)));
}
