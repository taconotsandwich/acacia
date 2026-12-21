use super::*;

#[test]
fn padded_rows_round_up_to_the_copy_alignment() {
    assert_eq!(
        padded_plane_row_bytes(BYTES_PER_PIXEL),
        Some(COPY_BYTES_PER_ROW_ALIGNMENT)
    );
    assert_eq!(padded_plane_row_bytes(64 * BYTES_PER_PIXEL), Some(256));
    assert_eq!(padded_plane_row_bytes(65 * BYTES_PER_PIXEL), Some(512));
    assert_eq!(padded_plane_row_bytes(u32::MAX), None);
}

#[test]
fn unpadding_keeps_each_rows_pixels_top_to_bottom() {
    let padded = 8;
    let rows = [1, 2, 3, 4, 9, 9, 9, 9, 5, 6, 7, 8, 9, 9, 9, 9];
    let mut out = [0; 8];

    unpad_rows(&rows, padded, 4, &mut out, 4, false);

    assert_eq!(out, [1, 2, 3, 4, 5, 6, 7, 8]);
}

#[test]
fn unpadding_bgra_swaps_red_and_blue_of_every_pixel() {
    let rows = [10, 20, 30, 40, 11, 21, 31, 41];
    let mut out = [0; 8];

    unpad_rows(&rows, 8, 8, &mut out, 8, true);

    assert_eq!(out, [30, 20, 10, 40, 31, 21, 11, 41]);
}

#[test]
fn unpadding_into_a_wider_stride_leaves_the_gap_alone() {
    let rows = [1, 2, 3, 4, 5, 6, 7, 8];
    let mut out = [0xEE; 12];

    unpad_rows(&rows, 4, 4, &mut out, 6, false);

    assert_eq!(out, [1, 2, 3, 4, 0xEE, 0xEE, 5, 6, 7, 8, 0xEE, 0xEE]);
}

#[test]
fn nv12_readback_layout_and_unpack_strip_row_padding() {
    assert_eq!(nv12_readback_layout(0, 4), None);
    assert_eq!(nv12_readback_layout(4, 0), None);
    let layout = nv12_readback_layout(5, 3).expect("odd dimensions resolve cleanly");
    assert_eq!(layout.width, 5);
    assert_eq!(layout.height, 3);
    assert_eq!(layout.chroma_width, 3);
    assert_eq!(layout.chroma_height, 2);
    assert_eq!(layout.y_bytes_per_row, 256);
    assert_eq!(layout.chroma_bytes_per_row, 256);
    assert_eq!(layout.chroma_offset, 768);
    assert_eq!(layout.total_bytes, 768 + 512);

    let mut staged = vec![0xAA; layout.total_bytes as usize];
    for row in 0..3 {
        let base = row * 256;
        staged[base..base + 5].copy_from_slice(&[1 + row as u8, 2, 3, 4, 5]);
    }
    for row in 0..2 {
        let base = 768 + row * 256;
        staged[base..base + 6].copy_from_slice(&[10 + row as u8, 20, 30, 40, 50, 60]);
    }
    let (y, uv) = unpack_nv12_planes(layout, &staged);
    assert_eq!(y, vec![1, 2, 3, 4, 5, 2, 2, 3, 4, 5, 3, 2, 3, 4, 5]);
    assert_eq!(uv, vec![10, 20, 30, 40, 50, 60, 11, 20, 30, 40, 50, 60]);
}

#[test]
fn read_exchange_nv12_rejects_foreign_device_and_invalid_dimensions() {
    use crate::test_helpers::backend::Fixture;
    use crate::texture_exchange::texture_exchange_over;

    let first = Fixture::with_resources();
    let second = Fixture::with_resources();
    let textures: Vec<_> = (0..2)
        .map(|_| {
            first
                .gpu
                .create_texture(&acacia_rhi::TextureDescriptor::new(
                    Extent3d {
                        width: 4,
                        height: 2,
                        depth_or_array_layers: 1,
                    },
                    acacia_rhi::TextureDimension::D2,
                    acacia_rhi::TextureFormat::Nv12,
                    acacia_rhi::TextureUsages::TEXTURE_BINDING | acacia_rhi::TextureUsages::COPY_SRC,
                ))
                .expect("mock nv12 texture")
        })
        .collect();
    let (mut producer, consumer) = texture_exchange_over(&first.gpu, textures);
    let slot = producer.acquire_slot(0).expect("ok").expect("slot 0");
    let frame = producer.publish(slot);

    let (_, foreign_consumer) = texture_exchange_over(
        &second.gpu,
        (0..2)
            .map(|_| {
                second
                    .gpu
                    .create_texture(&acacia_rhi::TextureDescriptor::new(
                        Extent3d {
                            width: 4,
                            height: 2,
                            depth_or_array_layers: 1,
                        },
                        acacia_rhi::TextureDimension::D2,
                        acacia_rhi::TextureFormat::Nv12,
                        acacia_rhi::TextureUsages::TEXTURE_BINDING,
                    ))
                    .expect("mock nv12 texture")
            })
            .collect(),
    );
    let foreign_err = read_exchange_nv12(&foreign_consumer, &frame).expect_err("foreign device rejected");
    assert!(foreign_err.to_string().contains("another GPU device"), "{foreign_err}");

    let mut bad_frame = frame;
    bad_frame.width = 0;
    let dim_err = read_exchange_nv12(&consumer, &bad_frame).expect_err("zero width rejected");
    assert!(dim_err.to_string().contains("invalid NV12"), "{dim_err}");
}

#[test]
fn read_exchange_nv12_copies_both_planes_and_marks_slot_sampled() {
    use crate::test_helpers::backend::{Fixture, TextureCopyRecord};
    use crate::texture_exchange::texture_exchange_over;

    let fixture = Fixture::with_resources();
    let layout = nv12_readback_layout(5, 3).expect("layout");
    let mut staged = vec![0xAA; layout.total_bytes as usize];
    for row in 0..3 {
        let base = row * 256;
        staged[base..base + 5].copy_from_slice(&[10 + row as u8, 11, 12, 13, 14]);
    }
    for row in 0..2 {
        let base = 768 + row * 256;
        staged[base..base + 6].copy_from_slice(&[20 + row as u8, 21, 22, 23, 24, 25]);
    }
    fixture.raw.state().map_bytes = staged;

    let textures: Vec<_> = (0..2)
        .map(|_| {
            fixture
                .gpu
                .create_texture(&acacia_rhi::TextureDescriptor::new(
                    Extent3d {
                        width: 5,
                        height: 3,
                        depth_or_array_layers: 1,
                    },
                    acacia_rhi::TextureDimension::D2,
                    acacia_rhi::TextureFormat::Nv12,
                    acacia_rhi::TextureUsages::TEXTURE_BINDING | acacia_rhi::TextureUsages::COPY_SRC,
                ))
                .expect("mock nv12 texture")
        })
        .collect();
    let (mut producer, consumer) = texture_exchange_over(&fixture.gpu, textures);
    let slot = producer.acquire_slot(0).expect("ok").expect("slot 0");
    let frame = producer.publish(slot);
    let slot1 = producer.acquire_slot(1).expect("ok").expect("slot 1");
    producer.publish(slot1);
    assert!(
        producer.is_spare(0).expect("ok"),
        "published frame without consumer::latest starts unlent once superseded"
    );

    fixture.raw.state().hold_completion = true;
    let (y, uv) = read_exchange_nv12(&consumer, &frame).expect("mock readback succeeds");
    assert_eq!(y, vec![10, 11, 12, 13, 14, 11, 11, 12, 13, 14, 12, 11, 12, 13, 14]);
    assert_eq!(uv, vec![20, 21, 22, 23, 24, 25, 21, 21, 22, 23, 24, 25]);
    assert!(
        !producer.is_spare(0).expect("ok"),
        "read_exchange_nv12 lends and marks slot 0 sampled until its copy submission completes"
    );

    let state = fixture.raw.state();
    assert_eq!(
        state.buffer_usages,
        vec![BufferUsages::MAP_READ | BufferUsages::COPY_DST]
    );
    assert_eq!(
        state.texture_copies,
        vec![
            TextureCopyRecord {
                aspect: TextureAspect::Plane0,
                width: 5,
                height: 3,
                offset: 0,
                bytes_per_row: Some(256),
                rows_per_image: Some(3),
            },
            TextureCopyRecord {
                aspect: TextureAspect::Plane1,
                width: 3,
                height: 2,
                offset: 768,
                bytes_per_row: Some(256),
                rows_per_image: Some(2),
            },
        ]
    );
    drop(state);
    fixture.raw.state().hold_completion = false;
    fixture.gpu.poll_wait().expect("poll wait");
    assert!(
        producer.is_spare(0).expect("ok"),
        "read_exchange_nv12 reports sampling submission so slot 0 becomes spare once completed"
    );
}

#[test]
fn separate_nv12_textures_copy_the_whole_aspect_of_each_plane() {
    use crate::test_helpers::backend::Fixture;
    use crate::{ExchangeView, TextureExchangeDescriptor, texture_exchange};
    use acacia_rhi::{TextureFormat, TextureUsages, TextureViewDescriptor};

    let fixture = Fixture::with_resources();
    let plane = |format, width, height| {
        let (mut producer, consumer) = texture_exchange(
            &fixture.gpu,
            TextureExchangeDescriptor {
                label: "readback plane",
                format,
                usage: TextureUsages::COPY_SRC,
                slots: 2,
            },
        );
        let slot = producer.acquire(width, height).unwrap().unwrap();
        (producer.publish(slot), consumer)
    };
    let (mut frame, consumer) = plane(TextureFormat::R8Unorm, 5, 3);
    let (chroma, _) = plane(TextureFormat::Rg8Unorm, 3, 2);
    frame.format = TextureFormat::Nv12;
    frame.view = ExchangeView::TwoPlane {
        luma: frame.texture.create_view(&TextureViewDescriptor::default()),
        chroma: chroma.texture.create_view(&TextureViewDescriptor::default()),
    };
    let layout = nv12_readback_layout(5, 3).unwrap();
    fixture.raw.state().map_bytes = vec![7; layout.total_bytes as usize];
    let (y, uv) = read_exchange_nv12(&consumer, &frame).unwrap();
    assert_eq!((y, uv), (vec![7; 15], vec![7; 12]));
    let state = fixture.raw.state();
    let copies: Vec<_> = state
        .texture_copies
        .iter()
        .map(|c| (c.aspect, c.width, c.height))
        .collect();
    assert_eq!(copies, [(TextureAspect::All, 5, 3), (TextureAspect::All, 3, 2)]);
}
