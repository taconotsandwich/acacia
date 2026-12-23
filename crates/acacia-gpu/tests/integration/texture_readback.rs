//! Integration test for `read_texture_rgba8`.
//!
//! Exercises the padded-copy + unpad path with a texture width that is NOT
//! 256-byte aligned (70 * 4 = 280 bytes/row, padded to 512), proving the
//! helper strips row padding correctly. Uses no render/material stack so the
//! `acacia-gpu` crate stays free of a render dependency cycle.
//!
//! Skips cleanly when no GPU adapter is available (headless CI); runs on Metal.

use acacia_gpu::{
    GpuError, RuntimeTextureRegistry, TextureFormat as GpuTextureFormat, TextureStore, read_texture_rgba8,
    read_texture_rgba8_into, test_helpers::try_init_gpu,
};
use acacia_rhi::{
    BufferDataLayout, Extent3d, TextureDescriptor, TextureDimension, TextureFormat, TextureUsages,
    TextureViewDescriptor,
};

#[test]
fn read_texture_rgba8_strips_row_padding() {
    let Some(gpu) = try_init_gpu() else { return };

    // Width chosen so unpadded row bytes (280) are not a multiple of 256.
    const WIDTH: u32 = 70;
    const HEIGHT: u32 = 3;
    const PIXELS: usize = (WIDTH * HEIGHT) as usize;

    // Deterministic known pattern, 4 bytes per pixel.
    let mut pattern = Vec::with_capacity(PIXELS * 4);
    for i in 0..PIXELS {
        let base = (i % 250) as u8;
        pattern.push(base);
        pattern.push(base.wrapping_add(1));
        pattern.push(base.wrapping_add(2));
        pattern.push(255);
    }

    let mut textures = TextureStore::new();
    let handle = textures.create(
        &gpu,
        &TextureDescriptor::new(
            Extent3d {
                width: WIDTH,
                height: HEIGHT,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            TextureFormat::Rgba8Unorm,
            TextureUsages::COPY_SRC | TextureUsages::COPY_DST,
        )
        .with_label("readback_pattern"),
    );

    assert_eq!(
        textures.texture(handle).unwrap().usage(),
        TextureUsages::COPY_SRC | TextureUsages::COPY_DST,
        "copy-only textures retain exactly the requested usage"
    );
    assert!(matches!(
        textures.view(handle),
        Err(GpuError::Rhi(acacia_rhi::RhiError::UsageMismatch { .. }))
    ));
    assert!(matches!(
        textures.create_texture_view(handle, &TextureViewDescriptor::default()),
        Err(GpuError::Rhi(acacia_rhi::RhiError::UsageMismatch { .. }))
    ));

    textures
        .write(
            &gpu,
            handle,
            &pattern,
            BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(WIDTH * 4),
                rows_per_image: Some(HEIGHT),
            },
            Extent3d {
                width: WIDTH,
                height: HEIGHT,
                depth_or_array_layers: 1,
            },
        )
        .expect("write readback pattern");

    let texture = textures.texture(handle).unwrap();
    let result = pollster::block_on(read_texture_rgba8(&gpu, texture, WIDTH, HEIGHT));

    assert_eq!(
        result.len(),
        PIXELS * 4,
        "readback length must be tightly packed width*height*4"
    );
    assert_eq!(
        result, pattern,
        "readback bytes must exactly match the written pattern (no row padding)"
    );
}

#[test]
fn read_texture_rgba8_into_places_rows_at_the_destination_stride() {
    let Some(gpu) = try_init_gpu() else { return };
    const WIDTH: u32 = 70;
    const HEIGHT: u32 = 3;
    const ROW_BYTES: usize = WIDTH as usize * 4;

    let pattern: Vec<u8> = (0..ROW_BYTES * HEIGHT as usize).map(|i| (i % 251) as u8).collect();
    let mut textures = TextureStore::new();
    let handle = textures.create(
        &gpu,
        &TextureDescriptor::new(
            Extent3d {
                width: WIDTH,
                height: HEIGHT,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            TextureFormat::Rgba8Unorm,
            TextureUsages::COPY_SRC | TextureUsages::COPY_DST,
        )
        .with_label("strided_readback_pattern"),
    );
    textures
        .write(
            &gpu,
            handle,
            &pattern,
            BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(WIDTH * 4),
                rows_per_image: Some(HEIGHT),
            },
            Extent3d {
                width: WIDTH,
                height: HEIGHT,
                depth_or_array_layers: 1,
            },
        )
        .expect("write strided readback pattern");
    let texture = textures.texture(handle).unwrap();

    // 512 is the staging row pitch, so the rows land in one copy; 300 is not.
    for stride in [512, 300] {
        let mut out = vec![0xab; stride * HEIGHT as usize];
        pollster::block_on(read_texture_rgba8_into(&gpu, texture, WIDTH, HEIGHT, &mut out, stride))
            .expect("read texture into a strided destination");
        for (row, expected) in pattern.as_chunks::<ROW_BYTES>().0.iter().enumerate() {
            let start = row * stride;
            assert_eq!(&out[start..start + ROW_BYTES], expected, "stride {stride}");
        }
        if stride == 300 {
            for row in 0..HEIGHT as usize {
                let gap = row * stride + ROW_BYTES..(row + 1) * stride;
                assert!(out[gap].iter().all(|&byte| byte == 0xab), "row {row}");
            }
        }
    }

    let mut short = vec![0; ROW_BYTES * HEIGHT as usize - 1];
    assert!(matches!(
        pollster::block_on(read_texture_rgba8_into(
            &gpu, texture, WIDTH, HEIGHT, &mut short, ROW_BYTES,
        )),
        Err(GpuError::Command(_))
    ));
}

/// The `Rgba8UnormSrgb` texture format (used by UI video surfaces so a
/// decoded sRGB frame samples correctly in the UI paint path) must allocate
/// an sRGB GPU texture, and its bytes must survive the CPU->GPU->CPU round trip
/// (sRGB-unorm stores bytes verbatim; the encoding only affects sampling).
#[test]
fn runtime_srgb_texture_allocates_srgb_and_roundtrips() {
    let Some(gpu) = try_init_gpu() else { return };

    const WIDTH: u32 = 4;
    const HEIGHT: u32 = 4;
    const PIXELS: usize = (WIDTH * HEIGHT) as usize;

    let mut registry = RuntimeTextureRegistry::new();
    let mut textures = TextureStore::new();
    let handle = registry
        .create(WIDTH, HEIGHT, GpuTextureFormat::Rgba8UnormSrgb, gpu.limits())
        .expect("non-zero runtime texture");

    let mut pixels = Vec::with_capacity(PIXELS * 4);
    for i in 0..PIXELS {
        pixels.extend_from_slice(&[(i as u8).wrapping_mul(7), 30, 200, 255]);
    }
    assert!(
        registry.set_pixels(handle, &pixels),
        "set_pixels accepts a tight buffer"
    );

    let gpu_handle = registry
        .ensure_gpu_texture(handle, &gpu, &mut textures)
        .expect("gpu texture allocated");
    let texture = textures.texture(gpu_handle).unwrap();
    assert_eq!(
        texture.format(),
        TextureFormat::Rgba8UnormSrgb,
        "Rgba8UnormSrgb runtime textures must back an sRGB GPU format"
    );

    let result = pollster::block_on(read_texture_rgba8(&gpu, texture, WIDTH, HEIGHT));
    assert_eq!(
        result, pixels,
        "sRGB-unorm stores bytes verbatim; readback must match the upload"
    );
}

#[test]
fn quadrant_render_readback_matches_cpu_reference_and_preserves_staging_sentinel() {
    use acacia_gpu::api::{
        BufferInitDescriptor, CommandEncoderDescriptor, RenderPassColorAttachment, RenderPassDescriptor,
        TexelCopyBufferInfo, TexelCopyTextureInfo,
    };
    use acacia_gpu::{GpuDevice, GpuTextureId};
    use acacia_rhi::{
        AttachmentOps, BufferUsages, COPY_BYTES_PER_ROW_ALIGNMENT, Color, LoadOp, Origin3d, StoreOp, TextureAspect,
    };

    const WIDTH: u32 = 8;
    const HEIGHT: u32 = 6;
    const CELL_W: u32 = 4;
    const CELL_H: u32 = 3;
    const SENTINEL: u8 = 0xa5;

    let Some(gpu) = try_init_gpu() else { return };

    fn clear_solid(gpu: &GpuDevice, textures: &TextureStore, handle: GpuTextureId, color: Color) {
        let view = textures.view(handle).unwrap();
        let attachments = [Some(RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: AttachmentOps {
                load: LoadOp::Clear(color),
                store: StoreOp::Store,
            },
        })];
        let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
            label: Some("quadrant clear"),
        });
        {
            let _pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("quadrant clear"),
                color_attachments: &attachments,
                ..Default::default()
            });
        }
        gpu.submit(encoder.finish()).unwrap();
    }

    let mut textures = TextureStore::new();
    let target = textures.create(
        &gpu,
        &TextureDescriptor::new(
            Extent3d {
                width: WIDTH,
                height: HEIGHT,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            TextureFormat::Rgba8Unorm,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC | TextureUsages::COPY_DST,
        )
        .with_label("quadrant_target"),
    );

    let quads = [
        (
            Color {
                r: 1.0,
                g: 0.0,
                b: 0.0,
                a: 1.0,
            },
            Origin3d { x: 0, y: 0, z: 0 },
        ),
        (
            Color {
                r: 0.0,
                g: 1.0,
                b: 0.0,
                a: 1.0,
            },
            Origin3d { x: CELL_W, y: 0, z: 0 },
        ),
        (
            Color {
                r: 0.0,
                g: 0.0,
                b: 1.0,
                a: 1.0,
            },
            Origin3d { x: 0, y: CELL_H, z: 0 },
        ),
        (
            Color {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 1.0,
            },
            Origin3d {
                x: CELL_W,
                y: CELL_H,
                z: 0,
            },
        ),
    ];

    let mut sources = Vec::new();
    for &(color, _) in &quads {
        let src = textures.create(
            &gpu,
            &TextureDescriptor::new(
                Extent3d {
                    width: CELL_W,
                    height: CELL_H,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                TextureFormat::Rgba8Unorm,
                TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
            ),
        );
        clear_solid(&gpu, &textures, src, color);
        sources.push(src);
    }

    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("compose quadrants"),
    });
    for (&src, &(_, origin)) in sources.iter().zip(&quads) {
        encoder.copy_texture_to_texture(
            TexelCopyTextureInfo {
                texture: textures.texture(src).unwrap(),
                mip_level: 0,
                origin: Origin3d::default(),
                aspect: TextureAspect::All,
            },
            TexelCopyTextureInfo {
                texture: textures.texture(target).unwrap(),
                mip_level: 0,
                origin,
                aspect: TextureAspect::All,
            },
            Extent3d {
                width: CELL_W,
                height: CELL_H,
                depth_or_array_layers: 1,
            },
        );
    }
    gpu.submit(encoder.finish()).unwrap();

    let mut expected = Vec::with_capacity((WIDTH * HEIGHT * 4) as usize);
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let px = match (x < CELL_W, y < CELL_H) {
                (true, true) => [255, 0, 0, 255],
                (false, true) => [0, 255, 0, 255],
                (true, false) => [0, 0, 255, 255],
                (false, false) => [255, 255, 255, 255],
            };
            expected.extend_from_slice(&px);
        }
    }

    let tex = textures.texture(target).unwrap();
    let tight = pollster::block_on(read_texture_rgba8(&gpu, tex, WIDTH, HEIGHT));
    assert_eq!(tight.len(), (WIDTH * HEIGHT * 4) as usize);
    assert_eq!(tight, expected);

    let row_bytes = WIDTH * 4;
    let padded_row = row_bytes.div_ceil(COPY_BYTES_PER_ROW_ALIGNMENT) * COPY_BYTES_PER_ROW_ALIGNMENT;
    let buf_size = u64::from(padded_row) * u64::from(HEIGHT);
    let staging = gpu
        .create_buffer_init(&BufferInitDescriptor {
            label: Some("quadrant sentinel staging"),
            contents: &vec![SENTINEL; buf_size as usize],
            usage: BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
        })
        .unwrap();
    let mut copy_enc = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("padded quadrant copy"),
    });
    copy_enc.copy_texture_to_buffer(
        TexelCopyTextureInfo {
            texture: tex,
            mip_level: 0,
            origin: Origin3d::default(),
            aspect: TextureAspect::All,
        },
        TexelCopyBufferInfo {
            buffer: &staging,
            layout: BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(padded_row),
                rows_per_image: Some(HEIGHT),
            },
        },
        Extent3d {
            width: WIDTH,
            height: HEIGHT,
            depth_or_array_layers: 1,
        },
    );
    let sub = gpu.submit(copy_enc.finish()).unwrap();
    let padded = pollster::block_on(gpu.read_buffer(&staging, 0..buf_size, Some(sub))).unwrap();
    for row in 0..HEIGHT as usize {
        let active_start = row * row_bytes as usize;
        let pad_start = row * padded_row as usize;
        assert_eq!(
            &padded[pad_start..pad_start + row_bytes as usize],
            &expected[active_start..active_start + row_bytes as usize]
        );
        assert!(
            padded[pad_start + row_bytes as usize..pad_start + padded_row as usize]
                .iter()
                .all(|&b| b == SENTINEL),
            "padding bytes in row {row} must remain sentinel {SENTINEL:#x}"
        );
    }

    textures.destroy(target).unwrap();
    for src in sources {
        textures.destroy(src).unwrap();
    }
    gpu.poll_and_destroy().unwrap();
}

#[test]
fn released_texture_reallocation_preserves_pixels_without_stale_bytes() {
    use acacia_gpu::api::{
        BufferInitDescriptor, CommandEncoderDescriptor, RenderPassColorAttachment, RenderPassDescriptor,
        TexelCopyBufferInfo, TexelCopyTextureInfo,
    };
    use acacia_gpu::{GpuDevice, GpuTextureId};
    use acacia_rhi::{
        AttachmentOps, BufferUsages, COPY_BYTES_PER_ROW_ALIGNMENT, Color, LoadOp, Origin3d, StoreOp, TextureAspect,
    };

    const BEFORE_W: u32 = 4;
    const BEFORE_H: u32 = 3;
    const AFTER_W: u32 = 7;
    const AFTER_H: u32 = 2;
    const SENTINEL: u8 = 0xa5;

    let Some(gpu) = try_init_gpu() else { return };

    fn clear_solid(gpu: &GpuDevice, textures: &TextureStore, handle: GpuTextureId, color: Color) {
        let view = textures.view(handle).unwrap();
        let attachments = [Some(RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: AttachmentOps {
                load: LoadOp::Clear(color),
                store: StoreOp::Store,
            },
        })];
        let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor { label: None });
        {
            let _pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: None,
                color_attachments: &attachments,
                ..Default::default()
            });
        }
        gpu.submit(encoder.finish()).unwrap();
    }

    let mut textures = TextureStore::new();
    let before = textures.create(
        &gpu,
        &TextureDescriptor::new(
            Extent3d {
                width: BEFORE_W,
                height: BEFORE_H,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            TextureFormat::Rgba8Unorm,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        )
        .with_label("resize_before"),
    );
    clear_solid(
        &gpu,
        &textures,
        before,
        Color {
            r: 1.0,
            g: 0.0,
            b: 0.0,
            a: 1.0,
        },
    );
    let before_bytes = pollster::block_on(read_texture_rgba8(
        &gpu,
        textures.texture(before).unwrap(),
        BEFORE_W,
        BEFORE_H,
    ));
    let expected_red: Vec<u8> = [255_u8, 0, 0, 255]
        .into_iter()
        .cycle()
        .take((BEFORE_W * BEFORE_H * 4) as usize)
        .collect();
    assert_eq!(before_bytes, expected_red);

    textures.release(before).unwrap();
    assert!(textures.texture(before).is_err());

    let after = textures.create(
        &gpu,
        &TextureDescriptor::new(
            Extent3d {
                width: AFTER_W,
                height: AFTER_H,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            TextureFormat::Rgba8Unorm,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        )
        .with_label("resize_after"),
    );
    assert_ne!(after, before);
    clear_solid(
        &gpu,
        &textures,
        after,
        Color {
            r: 0.0,
            g: 0.0,
            b: 1.0,
            a: 1.0,
        },
    );

    let after_tex = textures.texture(after).unwrap();
    let expected_blue: Vec<u8> = [0_u8, 0, 255, 255]
        .into_iter()
        .cycle()
        .take((AFTER_W * AFTER_H * 4) as usize)
        .collect();
    let after_tight = pollster::block_on(read_texture_rgba8(&gpu, after_tex, AFTER_W, AFTER_H));
    assert_eq!(after_tight.len(), expected_blue.len());
    assert_eq!(after_tight, expected_blue);

    let row_bytes = AFTER_W * 4;
    let padded_row = row_bytes.div_ceil(COPY_BYTES_PER_ROW_ALIGNMENT) * COPY_BYTES_PER_ROW_ALIGNMENT;
    let buf_size = u64::from(padded_row) * u64::from(AFTER_H);
    let staging = gpu
        .create_buffer_init(&BufferInitDescriptor {
            label: Some("resize sentinel staging"),
            contents: &vec![SENTINEL; buf_size as usize],
            usage: BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
        })
        .unwrap();
    let mut enc = gpu.create_command_encoder(&CommandEncoderDescriptor { label: None });
    enc.copy_texture_to_buffer(
        TexelCopyTextureInfo {
            texture: after_tex,
            mip_level: 0,
            origin: Origin3d::default(),
            aspect: TextureAspect::All,
        },
        TexelCopyBufferInfo {
            buffer: &staging,
            layout: BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(padded_row),
                rows_per_image: Some(AFTER_H),
            },
        },
        Extent3d {
            width: AFTER_W,
            height: AFTER_H,
            depth_or_array_layers: 1,
        },
    );
    let sub = gpu.submit(enc.finish()).unwrap();
    let padded = pollster::block_on(gpu.read_buffer(&staging, 0..buf_size, Some(sub))).unwrap();
    assert_eq!(padded.len(), buf_size as usize);
    for row in 0..AFTER_H as usize {
        let active_start = row * row_bytes as usize;
        let pad_start = row * padded_row as usize;
        assert_eq!(
            &padded[pad_start..pad_start + row_bytes as usize],
            &expected_blue[active_start..active_start + row_bytes as usize]
        );
        assert!(
            padded[pad_start + row_bytes as usize..pad_start + padded_row as usize]
                .iter()
                .all(|&b| b == SENTINEL),
            "padding bytes in resized row {row} must remain sentinel {SENTINEL:#x}"
        );
    }

    textures.destroy(after).unwrap();
    gpu.poll_and_destroy().unwrap();
}
