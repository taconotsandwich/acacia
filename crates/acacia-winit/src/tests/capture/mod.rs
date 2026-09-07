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

#[test]
fn warmup_frames_present_normally_before_the_requested_gpu_readback() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let texture = gpu
        .create_texture(&acacia_gpu::api::TextureDescriptor {
            label: Some("capture_frame_test"),
            size: Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: acacia_gpu::TextureDimension::D2,
            format: TextureFormat::Rgba8Unorm,
            usage: acacia_gpu::TextureUsages::COPY_SRC | acacia_gpu::TextureUsages::COPY_DST,
            view_formats: &[],
        })
        .unwrap();
    gpu.write_texture(
        TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: Origin3d::default(),
            aspect: TextureAspect::All,
        },
        &[17, 34, 51, 255],
        TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4),
            rows_per_image: Some(1),
        },
        Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
    )
    .unwrap();
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("acacia-frame-capture-{unique}.png"));
    let mut capture = FrameCapture {
        path: path.clone(),
        target_frame: 2,
        frame: 0,
        done: false,
    };
    for _ in 0..2 {
        assert!(
            !capture.needs_readback(),
            "warmup must present with its render submission"
        );
        assert!(!capture.on_frame(&gpu, &texture));
        assert!(!path.exists());
    }
    assert!(
        capture.needs_readback(),
        "the selected frame defers presentation until the copy"
    );
    assert!(capture.on_frame(&gpu, &texture));
    assert!(!capture.needs_readback());
    let bytes = std::fs::read(&path).unwrap();
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut pixels).unwrap();
    assert_eq!((info.width, info.height), (1, 1));
    assert_eq!(&pixels[..info.buffer_size()], &[17, 34, 51, 255]);
    std::fs::remove_file(path).unwrap();
}
