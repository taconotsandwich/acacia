use super::*;

#[test]
fn mip_count_follows_natural_chain_up_to_cap() {
    assert_eq!(scene_color_mip_count(1, 1), 1);
    assert_eq!(scene_color_mip_count(2, 2), 2);
    assert_eq!(scene_color_mip_count(8, 8), 4);
    assert_eq!(scene_color_mip_count(16, 8), 5);
    assert_eq!(scene_color_mip_count(32, 32), 6);
    // Capped at SCENE_COLOR_MAX_MIPS for real viewport sizes.
    assert_eq!(scene_color_mip_count(1920, 1080), SCENE_COLOR_MAX_MIPS);
    assert_eq!(scene_color_mip_count(0, 0), 1);
}

#[test]
fn copy_feature_slots() {
    let feature = SceneColorCopyFeature;
    assert_eq!(feature.id(), "acacia::scene_color_copy");
    assert_eq!(feature.requires(), vec![PipelineSlot::Color("hdr".into())]);
    assert_eq!(
        feature.produces(),
        vec![PipelineSlot::Buffer(SCENE_COLOR_READY.into())]
    );
}

#[test]
fn params_layout_is_16_bytes() {
    assert_eq!(std::mem::size_of::<SceneColorParamsGpu>(), 16);
}

/// GPU proof of the pyramid build: seed an 8x8 source with alternating
/// 1.0/0.0 columns in R, run cs_copy + cs_down through a real compute
/// pass, and read back the levels. Mip 0 must reproduce the source
/// exactly; every 2x2 box at level 1+ averages two ones and two zeros,
/// so all coarser levels must be exactly 0.5 (f16 0x3800).
#[test]
fn gpu_pyramid_box_averages_exactly() {
    let Ok(gpu) = GpuDevice::new(None) else {
        eprintln!("skipping scene_color pyramid test: no adapter available");
        return;
    };
    let device = gpu.device();

    const SIZE: u32 = 8;
    const ONE: u16 = 0x3C00; // f16 1.0
    const HALF: u16 = 0x3800; // f16 0.5

    // Source stands in for the graph's hdr sampled texture.
    let source = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("scene_color_test_src"),
        size: wgpu::Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba16Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let mut texels = Vec::with_capacity((SIZE * SIZE) as usize * 4);
    for _y in 0..SIZE {
        for x in 0..SIZE {
            let r = if x % 2 == 0 { ONE } else { 0u16 };
            texels.extend_from_slice(&[r, 0, 0, ONE]);
        }
    }
    gpu.queue().write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &source,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        bytemuck::cast_slice(&texels),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(SIZE * 8),
            rows_per_image: None,
        },
        wgpu::Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
    );
    let source_view = source.create_view(&Default::default());

    // A locally built layout matching PbrPipelineRes::scene_color_bg_layout.
    let fragment_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("scene_color_test_frag_bgl"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    });

    let target = SceneColorTarget::new(&gpu, &fragment_layout, SIZE, SIZE);
    assert_eq!(target.mip_count, 4, "8x8 has a natural 4-level chain");
    assert_eq!(target.down_bind_groups.len(), 3);

    let mut encoder =
        device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("scene_color_test_build"),
            timestamp_writes: None,
        });
        target.record_build(device, &mut pass, &source_view);
    }
    gpu.submit(encoder.finish());

    // Read back each level (8 bytes per texel, rows padded to 256).
    let read_level = |level: u32| -> Vec<u16> {
        let w = (SIZE >> level).max(1);
        let h = (SIZE >> level).max(1);
        let unpadded = w * 8;
        let padded = unpadded.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
            * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let staging = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scene_color_test_readback"),
            size: (padded * h) as u64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder =
            device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &target.texture,
                mip_level: level,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &staging,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        gpu.submit(encoder.finish());
        let slice = staging.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            tx.send(result).unwrap();
        });
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        rx.recv().unwrap().unwrap();
        let mapped = slice.get_mapped_range();
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h as usize {
            let row = &mapped[y * padded as usize..y * padded as usize + unpadded as usize];
            out.extend_from_slice(bytemuck::cast_slice::<u8, u16>(row));
        }
        out
    };

    // Mip 0 is a bit-exact copy of the source pattern.
    let mip0 = read_level(0);
    for y in 0..SIZE as usize {
        for x in 0..SIZE as usize {
            let r = mip0[(y * SIZE as usize + x) * 4];
            let expected = if x % 2 == 0 { ONE } else { 0 };
            assert_eq!(r, expected, "mip0 R at ({x},{y})");
        }
    }

    // Every coarser level box-averages two 1.0s and two 0.0s: exactly 0.5.
    for level in 1..target.mip_count {
        let data = read_level(level);
        let w = (SIZE >> level).max(1) as usize;
        let h = (SIZE >> level).max(1) as usize;
        for y in 0..h {
            for x in 0..w {
                let r = data[(y * w + x) * 4];
                let a = data[(y * w + x) * 4 + 3];
                assert_eq!(r, HALF, "mip{level} R at ({x},{y}) must be exactly 0.5");
                assert_eq!(a, ONE, "mip{level} A at ({x},{y}) must stay 1.0");
            }
        }
    }
    eprintln!(
        "scene_color pyramid: mip0 bit-exact copy verified, mips 1..{} exact 0.5 box averages",
        target.mip_count
    );
}
