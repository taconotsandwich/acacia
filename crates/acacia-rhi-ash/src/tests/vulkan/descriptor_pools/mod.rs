use acacia_rhi::{
    BindGroupDescriptor, BindGroupEntry, BindGroupHandle, BindGroupLayoutDescriptor, BindGroupLayoutEntry,
    BindGroupLayoutHandle, BindGroupLifetime, BindingResource, BindingType, BufferBinding, BufferBindingType,
    BufferDescriptor, BufferHandle, BufferUsages, CommandPacket, ComputePassPacket, Extent3d, FrameOperation,
    GraphicsFeatures, MemoryIntent, ObjectHandle, OrderedSubmission, PollMode, RhiDevice, SamplerBindingType,
    SamplerDescriptor, ShaderStages, TextureDescriptor, TextureDimension, TextureFormat, TextureSampleType,
    TextureUsages, TextureViewDescriptor, TextureViewDimension,
};
use ash::vk;

use super::*;
use crate::vulkan::{device::VulkanDevice, live_device::live_adapter};

fn create_buffer_layout(
    device: &VulkanDevice,
    label: &str,
    visibility: ShaderStages,
    ty: BufferBindingType,
) -> BindGroupLayoutHandle {
    device
        .create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some(label.into()),
            entries: vec![BindGroupLayoutEntry {
                binding: 0,
                visibility,
                ty: BindingType::Buffer {
                    ty,
                    has_dynamic_offset: false,
                    min_binding_size: Some(64),
                },
                count: None,
            }],
        })
        .unwrap()
}

fn create_single_buffer_group(
    device: &VulkanDevice,
    layout: BindGroupLayoutHandle,
    buffer: BufferHandle,
    lifetime: BindGroupLifetime,
    label: Option<&str>,
) -> BindGroupHandle {
    device
        .create_bind_group(&BindGroupDescriptor {
            label: label.map(str::to_owned),
            layout,
            entries: vec![BindGroupEntry {
                binding: 0,
                resource: BindingResource::Buffer(BufferBinding {
                    buffer,
                    offset: 0,
                    size: Some(64),
                }),
            }],
            lifetime,
        })
        .unwrap()
}

fn create_material_layout(device: &VulkanDevice, label: &str, textures: u32, samplers: u32) -> BindGroupLayoutHandle {
    let mut entries = vec![BindGroupLayoutEntry {
        binding: 0,
        visibility: ShaderStages::FRAGMENT,
        ty: BindingType::Buffer {
            ty: BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: Some(64),
        },
        count: None,
    }];
    for offset in 0..textures {
        entries.push(BindGroupLayoutEntry {
            binding: 1 + offset,
            visibility: ShaderStages::FRAGMENT,
            ty: BindingType::Texture {
                sample_type: TextureSampleType::Float { filterable: true },
                view_dimension: TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        });
    }
    for offset in 0..samplers {
        entries.push(BindGroupLayoutEntry {
            binding: 1 + textures + offset,
            visibility: ShaderStages::FRAGMENT,
            ty: BindingType::Sampler(SamplerBindingType::Filtering),
            count: None,
        });
    }
    device
        .create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some(label.into()),
            entries,
        })
        .unwrap()
}

fn create_material_group(
    device: &VulkanDevice,
    layout: BindGroupLayoutHandle,
    resources: (BufferHandle, acacia_rhi::TextureViewHandle, acacia_rhi::SamplerHandle),
    counts: (u32, u32),
    lifetime: BindGroupLifetime,
) -> BindGroupHandle {
    let (ubo, view, sampler) = resources;
    let (textures, samplers) = counts;
    let mut entries = vec![BindGroupEntry {
        binding: 0,
        resource: BindingResource::Buffer(BufferBinding {
            buffer: ubo,
            offset: 0,
            size: Some(64),
        }),
    }];
    for offset in 0..textures {
        entries.push(BindGroupEntry {
            binding: 1 + offset,
            resource: BindingResource::TextureView(view),
        });
    }
    for offset in 0..samplers {
        entries.push(BindGroupEntry {
            binding: 1 + textures + offset,
            resource: BindingResource::Sampler(sampler),
        });
    }
    device
        .create_bind_group(&BindGroupDescriptor {
            label: None,
            layout,
            entries,
            lifetime,
        })
        .unwrap()
}

#[test]
fn shared_pool_create_info_omits_free_descriptor_set() {
    for (kind, expected_max_sets) in [
        (PoolKind::Transient, SETS_PER_TRANSIENT_POOL),
        (PoolKind::Persistent, SETS_PER_PERSISTENT_POOL),
    ] {
        let capacities = shared_pool_sizes(kind, &[]);
        let info = shared_pool_create_info(kind, &capacities);
        assert!(
            !info.flags.contains(vk::DescriptorPoolCreateFlags::FREE_DESCRIPTOR_SET),
            "shared descriptor pools must not set FREE_DESCRIPTOR_SET"
        );
        assert_eq!(info.max_sets, expected_max_sets);
    }
}

#[test]
fn pool_budget_enforces_max_sets_and_descriptor_counts() {
    let capacities = shared_pool_sizes(PoolKind::Transient, &[]);
    let mut pool = SharedDescriptorPool::new(vk::DescriptorPool::null(), PoolKind::Transient, capacities);
    let four_samplers = [vk::DescriptorPoolSize {
        ty: vk::DescriptorType::SAMPLER,
        descriptor_count: 4,
    }];

    for _ in 0..64 {
        assert!(pool.can_fit(&four_samplers));
        pool.record_allocation(&four_samplers);
    }
    // 64 * 4 = 256 samplers fills the transient SAMPLER budget even though allocated_sets < 256.
    assert!(!pool.can_fit(&four_samplers));
    assert!(pool.has_remaining_sets());
    assert!(pool.can_fit(&[]));

    pool.reset_tracking();
    assert!(pool.can_fit(&four_samplers));

    for _ in 0..SETS_PER_TRANSIENT_POOL {
        assert!(pool.can_fit(&[]));
        pool.record_allocation(&[]);
    }
    assert!(!pool.has_remaining_sets());
    assert!(!pool.can_fit(&[]));
}

#[test]
fn persistent_pool_budget_fits_256_pbr_sets() {
    let capacities = shared_pool_sizes(PoolKind::Persistent, &[]);
    let mut pool = SharedDescriptorPool::new(vk::DescriptorPool::null(), PoolKind::Persistent, capacities);
    let pbr = [
        vk::DescriptorPoolSize {
            ty: vk::DescriptorType::UNIFORM_BUFFER,
            descriptor_count: 1,
        },
        vk::DescriptorPoolSize {
            ty: vk::DescriptorType::SAMPLED_IMAGE,
            descriptor_count: 10,
        },
        vk::DescriptorPoolSize {
            ty: vk::DescriptorType::SAMPLER,
            descriptor_count: 4,
        },
    ];

    for _ in 0..SETS_PER_PERSISTENT_POOL {
        assert!(pool.can_fit(&pbr));
        pool.record_allocation(&pbr);
    }
    assert!(!pool.has_remaining_sets());
    assert!(!pool.can_fit(&pbr));
}

#[test]
fn live_bind_groups_share_a_pool_instead_of_one_pool_per_group() {
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
    let buffer = device
        .create_buffer(&BufferDescriptor {
            label: Some("shared pool buffer".into()),
            size: 64,
            usage: BufferUsages::UNIFORM,
            memory: MemoryIntent::GpuOnly,
        })
        .unwrap();
    let layout = create_buffer_layout(
        &device,
        "shared pool layout",
        ShaderStages::COMPUTE,
        BufferBindingType::Uniform,
    );
    let mut groups = Vec::new();
    for _ in 0..32 {
        groups.push(create_single_buffer_group(
            &device,
            layout,
            buffer,
            BindGroupLifetime::Transient,
            None,
        ));
    }
    assert_eq!(device.descriptor_pools.pools_created(), 1);
    assert_eq!(device.descriptor_pools.live_transient_pools(), 1);
    assert_eq!(device.descriptor_pools.live_persistent_pools(), 0);
    for group in groups {
        device.destroy(ObjectHandle::BindGroup(group)).unwrap();
    }
    assert_eq!(device.descriptor_pools.pool_resets(), 1);
    device.destroy(ObjectHandle::BindGroupLayout(layout)).unwrap();
    device.destroy(ObjectHandle::Buffer(buffer)).unwrap();
}

#[test]
fn live_persistent_pool_fits_256_pbr_sets_on_device() {
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
    let ubo = device
        .create_buffer(&BufferDescriptor {
            label: Some("pbr pool ubo".into()),
            size: 64,
            usage: BufferUsages::UNIFORM,
            memory: MemoryIntent::GpuOnly,
        })
        .unwrap();
    let texture = device
        .create_texture(&TextureDescriptor {
            label: Some("pbr pool tex".into()),
            size: Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::TEXTURE_BINDING,
            memory: MemoryIntent::GpuOnly,
            view_formats: Vec::new(),
        })
        .unwrap();
    let view = device
        .create_texture_view(texture, &TextureViewDescriptor::default())
        .unwrap();
    let sampler = device.create_sampler(&SamplerDescriptor::default()).unwrap();
    let pbr_layout = create_material_layout(&device, "pbr 256", 10, 4);

    let mut groups = Vec::with_capacity(SETS_PER_PERSISTENT_POOL as usize);
    for _ in 0..SETS_PER_PERSISTENT_POOL {
        groups.push(create_material_group(
            &device,
            pbr_layout,
            (ubo, view, sampler),
            (10, 4),
            BindGroupLifetime::Persistent,
        ));
    }
    assert_eq!(
        device.descriptor_pools.live_persistent_pools(),
        1,
        "256 PBR persistent sets must fit in a single persistent pool"
    );
    assert_eq!(device.descriptor_pools.pools_created(), 1);

    for group in groups {
        device.destroy(ObjectHandle::BindGroup(group)).unwrap();
    }
    assert_eq!(device.descriptor_pools.pool_resets(), 1);
    device.destroy(ObjectHandle::BindGroupLayout(pbr_layout)).unwrap();
    device.destroy(ObjectHandle::Sampler(sampler)).unwrap();
    device.destroy(ObjectHandle::TextureView(view)).unwrap();
    device.destroy(ObjectHandle::Texture(texture)).unwrap();
    device.destroy(ObjectHandle::Buffer(ubo)).unwrap();
}

#[test]
fn live_persistent_pool_with_exhausted_type_still_serves_smaller_sets() {
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
    let ubo = device
        .create_buffer(&BufferDescriptor {
            label: Some("stylized ubo".into()),
            size: 64,
            usage: BufferUsages::UNIFORM,
            memory: MemoryIntent::GpuOnly,
        })
        .unwrap();
    let texture = device
        .create_texture(&TextureDescriptor {
            label: Some("stylized tex".into()),
            size: Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::TEXTURE_BINDING,
            memory: MemoryIntent::GpuOnly,
            view_formats: Vec::new(),
        })
        .unwrap();
    let view = device
        .create_texture_view(texture, &TextureViewDescriptor::default())
        .unwrap();
    let sampler = device.create_sampler(&SamplerDescriptor::default()).unwrap();
    // Stylized layout: 1 UBO + 8 SAMPLED_IMAGE + 8 SAMPLER -> 128 sets exhaust the
    // 1024 SAMPLER budget while leaving 128 set slots and 384 UBOs free in pool 0.
    let stylized_layout = create_material_layout(&device, "stylized", 8, 8);
    let ubo_layout = create_buffer_layout(&device, "small ubo", ShaderStages::FRAGMENT, BufferBindingType::Uniform);

    let mut groups = Vec::new();
    for _ in 0..129 {
        groups.push(create_material_group(
            &device,
            stylized_layout,
            (ubo, view, sampler),
            (8, 8),
            BindGroupLifetime::Persistent,
        ));
    }
    // 128 sets filled pool 0's SAMPLER budget; the 129th opened pool 1.
    assert_eq!(device.descriptor_pools.live_persistent_pools(), 2);

    // Fill pool 1's remaining 255 set slots plus pool 0's remaining 128 set slots
    // (383 UBO-only persistent sets total) without opening a third pool.
    for _ in 0..383 {
        groups.push(create_single_buffer_group(
            &device,
            ubo_layout,
            ubo,
            BindGroupLifetime::Persistent,
            None,
        ));
    }
    assert_eq!(
        device.descriptor_pools.live_persistent_pools(),
        2,
        "a persistent pool that ran out of one descriptor type must still serve smaller sets"
    );

    for group in groups {
        device.destroy(ObjectHandle::BindGroup(group)).unwrap();
    }
    device.destroy(ObjectHandle::BindGroupLayout(ubo_layout)).unwrap();
    device.destroy(ObjectHandle::BindGroupLayout(stylized_layout)).unwrap();
    device.destroy(ObjectHandle::Sampler(sampler)).unwrap();
    device.destroy(ObjectHandle::TextureView(view)).unwrap();
    device.destroy(ObjectHandle::Texture(texture)).unwrap();
    device.destroy(ObjectHandle::Buffer(ubo)).unwrap();
}

#[test]
fn live_full_shared_pools_with_pbr_and_compute_sets_never_overflow() {
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
    let ubo = device
        .create_buffer(&BufferDescriptor {
            label: Some("pbr ubo".into()),
            size: 64,
            usage: BufferUsages::UNIFORM,
            memory: MemoryIntent::GpuOnly,
        })
        .unwrap();
    let ssbo = device
        .create_buffer(&BufferDescriptor {
            label: Some("hiz ssbo".into()),
            size: 64,
            usage: BufferUsages::STORAGE,
            memory: MemoryIntent::GpuOnly,
        })
        .unwrap();
    let texture = device
        .create_texture(&TextureDescriptor {
            label: Some("pbr texture".into()),
            size: Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::TEXTURE_BINDING,
            memory: MemoryIntent::GpuOnly,
            view_formats: Vec::new(),
        })
        .unwrap();
    let view = device
        .create_texture_view(texture, &TextureViewDescriptor::default())
        .unwrap();
    let sampler = device.create_sampler(&SamplerDescriptor::default()).unwrap();

    let pbr_layout = create_material_layout(&device, "pbr material", 10, 4);
    let ubo_only_layout = create_buffer_layout(&device, "ubo only", ShaderStages::FRAGMENT, BufferBindingType::Uniform);
    let hiz_layout = device
        .create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("hiz cull".into()),
            entries: vec![
                BindGroupLayoutEntry {
                    binding: 0,
                    visibility: ShaderStages::COMPUTE,
                    ty: BindingType::Buffer {
                        ty: BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: Some(64),
                    },
                    count: None,
                },
                BindGroupLayoutEntry {
                    binding: 1,
                    visibility: ShaderStages::COMPUTE,
                    ty: BindingType::Buffer {
                        ty: BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: Some(64),
                    },
                    count: None,
                },
                BindGroupLayoutEntry {
                    binding: 2,
                    visibility: ShaderStages::COMPUTE,
                    ty: BindingType::Texture {
                        sample_type: TextureSampleType::Float { filterable: false },
                        view_dimension: TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        })
        .unwrap();

    let make_hiz = || {
        device
            .create_bind_group(&BindGroupDescriptor {
                label: None,
                layout: hiz_layout,
                entries: vec![
                    BindGroupEntry {
                        binding: 0,
                        resource: BindingResource::Buffer(BufferBinding {
                            buffer: ubo,
                            offset: 0,
                            size: Some(64),
                        }),
                    },
                    BindGroupEntry {
                        binding: 1,
                        resource: BindingResource::Buffer(BufferBinding {
                            buffer: ssbo,
                            offset: 0,
                            size: Some(64),
                        }),
                    },
                    BindGroupEntry {
                        binding: 2,
                        resource: BindingResource::TextureView(view),
                    },
                ],
                lifetime: BindGroupLifetime::Transient,
            })
            .unwrap()
    };

    let mut live = Vec::new();
    for _ in 0..16 {
        for _ in 0..11 {
            live.push(create_single_buffer_group(
                &device,
                ubo_only_layout,
                ubo,
                BindGroupLifetime::Persistent,
                None,
            ));
        }
        for _ in 0..156 {
            live.push(create_material_group(
                &device,
                pbr_layout,
                (ubo, view, sampler),
                (10, 4),
                BindGroupLifetime::Persistent,
            ));
        }
        for _ in 0..5 {
            live.push(make_hiz());
        }
    }

    for group in live {
        device.destroy(ObjectHandle::BindGroup(group)).unwrap();
    }
    assert!(
        device.descriptor_pools.live_pools() <= MAX_CLEAN_DESCRIPTOR_POOLS * 2 + 1,
        "expected excess pools destroyed after draining, got {}",
        device.descriptor_pools.live_pools()
    );
    device.destroy(ObjectHandle::BindGroupLayout(hiz_layout)).unwrap();
    device.destroy(ObjectHandle::BindGroupLayout(ubo_only_layout)).unwrap();
    device.destroy(ObjectHandle::BindGroupLayout(pbr_layout)).unwrap();
    device.destroy(ObjectHandle::Sampler(sampler)).unwrap();
    device.destroy(ObjectHandle::TextureView(view)).unwrap();
    device.destroy(ObjectHandle::Texture(texture)).unwrap();
    device.destroy(ObjectHandle::Buffer(ssbo)).unwrap();
    device.destroy(ObjectHandle::Buffer(ubo)).unwrap();
}

#[test]
fn live_case_a_distinct_layouts_stays_flat() {
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
    let ubo = device
        .create_buffer(&BufferDescriptor {
            label: Some("case a ubo".into()),
            size: 64,
            usage: BufferUsages::UNIFORM,
            memory: MemoryIntent::GpuOnly,
        })
        .unwrap();
    let ssbo = device
        .create_buffer(&BufferDescriptor {
            label: Some("case a ssbo".into()),
            size: 64,
            usage: BufferUsages::STORAGE,
            memory: MemoryIntent::GpuOnly,
        })
        .unwrap();
    let persistent_layout = create_buffer_layout(
        &device,
        "case a persistent",
        ShaderStages::FRAGMENT,
        BufferBindingType::Uniform,
    );
    let transient_layout = create_buffer_layout(
        &device,
        "case a transient",
        ShaderStages::COMPUTE,
        BufferBindingType::Storage { read_only: false },
    );

    let mut persistent: Vec<BindGroupHandle> = (0..100)
        .map(|_| create_single_buffer_group(&device, persistent_layout, ubo, BindGroupLifetime::Persistent, None))
        .collect();
    let mut replace_index = 0usize;
    let mut samples = Vec::new();
    for frame in 1..=400usize {
        if frame.is_multiple_of(4) {
            let old = persistent[replace_index];
            device.destroy(ObjectHandle::BindGroup(old)).unwrap();
            persistent[replace_index] =
                create_single_buffer_group(&device, persistent_layout, ubo, BindGroupLifetime::Persistent, None);
            replace_index = (replace_index + 1) % persistent.len();
        }
        let mut transients = Vec::with_capacity(1000);
        for _ in 0..1000 {
            transients.push(create_single_buffer_group(
                &device,
                transient_layout,
                ssbo,
                BindGroupLifetime::Transient,
                None,
            ));
        }
        for group in transients {
            device.destroy(ObjectHandle::BindGroup(group)).unwrap();
        }
        device.descriptor_pools.advance_frame(&device.owner);
        if matches!(frame, 100 | 200 | 300 | 400) {
            samples.push(device.descriptor_pools.live_pools());
        }
    }
    // 1 persistent pool + at most 6 transient pools (3 ring slots + 3 clean overflow pools).
    assert!(
        samples.iter().all(|&count| count <= 8),
        "expected Case A live pools <= 8, got {samples:?}"
    );
    assert_eq!(samples[0], samples[3], "Case A live pools must stay flat: {samples:?}");
    for group in persistent {
        device.destroy(ObjectHandle::BindGroup(group)).unwrap();
    }
    device.destroy(ObjectHandle::BindGroupLayout(transient_layout)).unwrap();
    device
        .destroy(ObjectHandle::BindGroupLayout(persistent_layout))
        .unwrap();
    device.destroy(ObjectHandle::Buffer(ssbo)).unwrap();
    device.destroy(ObjectHandle::Buffer(ubo)).unwrap();
}

#[test]
fn live_case_b_shared_layout_stays_flat() {
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
    let ubo = device
        .create_buffer(&BufferDescriptor {
            label: Some("case b ubo".into()),
            size: 64,
            usage: BufferUsages::UNIFORM,
            memory: MemoryIntent::GpuOnly,
        })
        .unwrap();
    let shared_layout = create_buffer_layout(
        &device,
        "case b shared",
        ShaderStages::FRAGMENT,
        BufferBindingType::Uniform,
    );

    let mut persistent: Vec<BindGroupHandle> = (0..100)
        .map(|_| create_single_buffer_group(&device, shared_layout, ubo, BindGroupLifetime::Persistent, None))
        .collect();
    let mut replace_index = 0usize;
    let mut samples = Vec::new();
    for frame in 1..=400usize {
        if frame.is_multiple_of(4) {
            let old = persistent[replace_index];
            device.destroy(ObjectHandle::BindGroup(old)).unwrap();
            persistent[replace_index] =
                create_single_buffer_group(&device, shared_layout, ubo, BindGroupLifetime::Persistent, None);
            replace_index = (replace_index + 1) % persistent.len();
        }
        let mut transients = Vec::with_capacity(1000);
        for _ in 0..1000 {
            transients.push(create_single_buffer_group(
                &device,
                shared_layout,
                ubo,
                BindGroupLifetime::Transient,
                None,
            ));
        }
        for group in transients {
            device.destroy(ObjectHandle::BindGroup(group)).unwrap();
        }
        device.descriptor_pools.advance_frame(&device.owner);
        if matches!(frame, 100 | 200 | 300 | 400) {
            samples.push(device.descriptor_pools.live_pools());
        }
    }
    assert!(
        samples.iter().all(|&count| count <= 8),
        "expected Case B live pools <= 8, got {samples:?}"
    );
    assert_eq!(samples[0], samples[3], "Case B live pools must stay flat: {samples:?}");
    for group in persistent {
        device.destroy(ObjectHandle::BindGroup(group)).unwrap();
    }
    device.destroy(ObjectHandle::BindGroupLayout(shared_layout)).unwrap();
    device.destroy(ObjectHandle::Buffer(ubo)).unwrap();
}

#[test]
fn live_persistent_pools_recycle_when_all_sets_drop() {
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
    let ubo = device
        .create_buffer(&BufferDescriptor {
            label: Some("recycle ubo".into()),
            size: 64,
            usage: BufferUsages::UNIFORM,
            memory: MemoryIntent::GpuOnly,
        })
        .unwrap();
    let layout = create_buffer_layout(
        &device,
        "recycle persistent",
        ShaderStages::FRAGMENT,
        BufferBindingType::Uniform,
    );

    let mut first_wave = Vec::with_capacity(300);
    for _ in 0..300 {
        first_wave.push(create_single_buffer_group(
            &device,
            layout,
            ubo,
            BindGroupLifetime::Persistent,
            None,
        ));
    }
    let created_after_fill = device.descriptor_pools.pools_created();
    assert_eq!(created_after_fill, 2);
    for group in first_wave {
        device.destroy(ObjectHandle::BindGroup(group)).unwrap();
    }
    let mut second_wave = Vec::with_capacity(300);
    for _ in 0..300 {
        second_wave.push(create_single_buffer_group(
            &device,
            layout,
            ubo,
            BindGroupLifetime::Persistent,
            None,
        ));
    }
    assert_eq!(
        device.descriptor_pools.pools_created(),
        created_after_fill,
        "expected reset persistent pools to be reused without creating new ones"
    );
    for group in second_wave {
        device.destroy(ObjectHandle::BindGroup(group)).unwrap();
    }
    device.destroy(ObjectHandle::BindGroupLayout(layout)).unwrap();
    device.destroy(ObjectHandle::Buffer(ubo)).unwrap();
}

#[test]
fn live_in_flight_transients_dropped_within_two_ring_cycles_succeed() {
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
    let ubo = device
        .create_buffer(&BufferDescriptor {
            label: Some("in-flight ubo".into()),
            size: 64,
            usage: BufferUsages::UNIFORM,
            memory: MemoryIntent::GpuOnly,
        })
        .unwrap();
    let layout = create_buffer_layout(
        &device,
        "in-flight transient",
        ShaderStages::COMPUTE,
        BufferBindingType::Uniform,
    );

    let mut in_flight: VecDeque<Vec<BindGroupHandle>> = VecDeque::new();
    for _ in 0..20 {
        let mut frame_sets = Vec::with_capacity(16);
        for _ in 0..16 {
            frame_sets.push(create_single_buffer_group(
                &device,
                layout,
                ubo,
                BindGroupLifetime::Transient,
                Some("in_flight_transient"),
            ));
        }
        in_flight.push_back(frame_sets);
        device.descriptor_pools.advance_frame(&device.owner);
        if in_flight.len() >= DESCRIPTOR_RING_FRAMES
            && let Some(finished) = in_flight.pop_front()
        {
            for group in finished {
                device.destroy(ObjectHandle::BindGroup(group)).unwrap();
            }
        }
    }
    for batch in in_flight {
        for group in batch {
            device.destroy(ObjectHandle::BindGroup(group)).unwrap();
        }
    }
    assert_eq!(device.descriptor_pools.live_persistent_pools(), 0);
    assert!(device.descriptor_pools.live_pools() <= MAX_CLEAN_DESCRIPTOR_POOLS + DESCRIPTOR_RING_FRAMES);
    device.destroy(ObjectHandle::BindGroupLayout(layout)).unwrap();
    device.destroy(ObjectHandle::Buffer(ubo)).unwrap();
}

#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "leaked_surface_transient")]
fn live_stale_transient_panics_naming_label_with_advances() {
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        panic!("leaked_surface_transient (skipped without adapter)");
    };
    let ubo = device
        .create_buffer(&BufferDescriptor {
            label: Some("stale surface ubo".into()),
            size: 64,
            usage: BufferUsages::UNIFORM,
            memory: MemoryIntent::GpuOnly,
        })
        .unwrap();
    let layout = create_buffer_layout(
        &device,
        "stale surface layout",
        ShaderStages::FRAGMENT,
        BufferBindingType::Uniform,
    );
    let _leaked = create_single_buffer_group(
        &device,
        layout,
        ubo,
        BindGroupLifetime::Transient,
        Some("leaked_surface_transient"),
    );
    for _ in 0..(DESCRIPTOR_RING_FRAMES * 2) {
        let id = device
            .submit(OrderedSubmission {
                label: None,
                packets: vec![CommandPacket {
                    label: None,
                    operations: vec![FrameOperation::Compute(ComputePassPacket {
                        label: None,
                        timestamp_writes: None,
                        commands: Vec::new(),
                    })],
                }],
            })
            .unwrap();
        device.poll(PollMode::WaitFor(id)).unwrap();
        device.descriptor_pools.advance_frame(&device.owner);
    }
}

#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "leaked_headless_transient")]
fn live_stale_transient_panics_naming_label_headless() {
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        panic!("leaked_headless_transient (skipped without adapter)");
    };
    let ubo = device
        .create_buffer(&BufferDescriptor {
            label: Some("stale headless ubo".into()),
            size: 64,
            usage: BufferUsages::UNIFORM,
            memory: MemoryIntent::GpuOnly,
        })
        .unwrap();
    let layout = create_buffer_layout(
        &device,
        "stale headless layout",
        ShaderStages::FRAGMENT,
        BufferBindingType::Uniform,
    );
    let _leaked = create_single_buffer_group(
        &device,
        layout,
        ubo,
        BindGroupLifetime::Transient,
        Some("leaked_headless_transient"),
    );
    for _ in 0..(DESCRIPTOR_RING_FRAMES * 2) {
        let id = device
            .submit(OrderedSubmission {
                label: None,
                packets: vec![CommandPacket {
                    label: None,
                    operations: vec![FrameOperation::Compute(ComputePassPacket {
                        label: None,
                        timestamp_writes: None,
                        commands: Vec::new(),
                    })],
                }],
            })
            .unwrap();
        device.poll(PollMode::WaitFor(id)).unwrap();
    }
}

#[cfg(debug_assertions)]
#[test]
fn live_pipelined_headless_submissions_do_not_age_fresh_transients() {
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
    let ubo = device
        .create_buffer(&BufferDescriptor {
            label: Some("pipelined ubo".into()),
            size: 64,
            usage: BufferUsages::UNIFORM,
            memory: MemoryIntent::GpuOnly,
        })
        .unwrap();
    let layout = create_buffer_layout(
        &device,
        "pipelined layout",
        ShaderStages::FRAGMENT,
        BufferBindingType::Uniform,
    );

    // Queue more than two ring cycles of pass submissions without waiting.
    let mut last_id = None;
    for _ in 0..(DESCRIPTOR_RING_FRAMES * 2 + 2) {
        let id = device
            .submit(OrderedSubmission {
                label: None,
                packets: vec![CommandPacket {
                    label: None,
                    operations: vec![FrameOperation::Compute(ComputePassPacket {
                        label: None,
                        timestamp_writes: None,
                        commands: Vec::new(),
                    })],
                }],
            })
            .unwrap();
        last_id = Some(id);
    }
    // Create a fresh transient AFTER those submissions were queued; reaping them
    // must not age this brand-new bind group.
    let fresh = create_single_buffer_group(
        &device,
        layout,
        ubo,
        BindGroupLifetime::Transient,
        Some("fresh_after_backlog"),
    );
    device.poll(PollMode::WaitFor(last_id.unwrap())).unwrap();
    device.destroy(ObjectHandle::BindGroup(fresh)).unwrap();
    device.destroy(ObjectHandle::BindGroupLayout(layout)).unwrap();
    device.destroy(ObjectHandle::Buffer(ubo)).unwrap();
}

#[cfg(debug_assertions)]
#[test]
fn live_uncompleted_submissions_past_six_advances_do_not_panic() {
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
    let ubo = device
        .create_buffer(&BufferDescriptor {
            label: Some("uncompleted ubo".into()),
            size: 64,
            usage: BufferUsages::UNIFORM,
            memory: MemoryIntent::GpuOnly,
        })
        .unwrap();
    let layout = create_buffer_layout(
        &device,
        "uncompleted layout",
        ShaderStages::FRAGMENT,
        BufferBindingType::Uniform,
    );
    let in_flight = create_single_buffer_group(
        &device,
        layout,
        ubo,
        BindGroupLifetime::Transient,
        Some("in_flight_uncompleted_transient"),
    );
    let (_blocker_id, blocker_fence) =
        crate::vulkan::submission::queue_wait_tests::submit_unsignaled_with_bind_group(&device, in_flight);
    // Drop the caller's table handle; only the uncompleted submission retains the bind group.
    device.destroy(ObjectHandle::BindGroup(in_flight)).unwrap();

    let mut last_id = None;
    for _ in 0..(DESCRIPTOR_RING_FRAMES * 2 + 2) {
        let id = device
            .submit(OrderedSubmission {
                label: None,
                packets: vec![CommandPacket {
                    label: None,
                    operations: vec![FrameOperation::Compute(ComputePassPacket {
                        label: None,
                        timestamp_writes: None,
                        commands: Vec::new(),
                    })],
                }],
            })
            .unwrap();
        last_id = Some(id);
        device.descriptor_pools.advance_frame(&device.owner);
    }

    crate::vulkan::submission::queue_wait_tests::signal(&device, blocker_fence);
    device.poll(PollMode::WaitFor(last_id.unwrap())).unwrap();
    device.destroy(ObjectHandle::BindGroupLayout(layout)).unwrap();
    device.destroy(ObjectHandle::Buffer(ubo)).unwrap();
}
