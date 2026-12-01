use acacia_gpu::api::CommandEncoderDescriptor;
use acacia_gpu::{
    BufferPool, BufferStore, GpuBufferId, GpuTextureId, TexturePool, TextureStore, test_helpers::try_init_gpu,
};
use acacia_rhi::{
    BufferDescriptor, BufferUsages, Extent3d, TextureDescriptor, TextureDimension, TextureFormat, TextureUsages,
};

#[test]
fn buffer_store_churn_never_revalidates_stale_handles() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut store = BufferStore::new();
    let sizes = [64, 256, 1_024, 4_096, 16_384, 65_536];

    for _ in 0..10 {
        let handles = (0..500)
            .map(|index| {
                store.create(
                    &gpu,
                    &BufferDescriptor::labeled(
                        "buffer churn",
                        sizes[index % sizes.len()],
                        BufferUsages::STORAGE | BufferUsages::COPY_DST,
                    ),
                )
            })
            .collect::<Vec<_>>();
        assert!(handles.iter().all(|handle| store.get(*handle).is_ok()));
        for handle in handles.iter().rev() {
            store.destroy(*handle).unwrap();
        }
        assert!(handles.iter().all(|handle| store.get(*handle).is_err()));
    }
}

#[test]
fn texture_pool_thrash_reuses_one_allocation_set() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut textures = TextureStore::new();
    let mut pool = TexturePool::new();
    let descriptor = TextureDescriptor::new(
        Extent3d {
            width: 128,
            height: 128,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        TextureFormat::Rgba8Unorm,
        TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
    )
    .with_label("texture pool stress");
    let mut first_round = Vec::<GpuTextureId>::new();

    for round in 0..20 {
        let handles = (0..200)
            .map(|_| pool.acquire(&mut textures, &gpu, &descriptor))
            .collect::<Vec<_>>();
        if round == 0 {
            first_round.clone_from(&handles);
        } else {
            assert!(handles.iter().all(|handle| first_round.contains(handle)));
        }
        for handle in handles {
            pool.release(handle);
        }
        assert_eq!(pool.available_count(), 200);
        assert_eq!(pool.in_use_count(), 0);
    }
}

#[test]
fn buffer_pool_thrash_and_eviction_keep_live_handles_valid() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut buffers = BufferStore::new();
    let mut pool = BufferPool::new();
    let sizes = [64, 256, 1_024, 4_096, 16_384, 65_536];

    for _ in 0..20 {
        let handles = (0..200)
            .map(|index| {
                pool.acquire(
                    &mut buffers,
                    &gpu,
                    &BufferDescriptor::labeled(
                        "buffer pool stress",
                        sizes[index % sizes.len()],
                        BufferUsages::STORAGE | BufferUsages::COPY_DST,
                    ),
                )
            })
            .collect::<Vec<GpuBufferId>>();
        assert!(handles.iter().all(|handle| buffers.get(*handle).is_ok()));
        for handle in handles {
            pool.release(handle);
        }
    }

    assert_eq!(pool.available_count(), 200);
    pool.evict_stale(&mut buffers, 0);
    assert_eq!(pool.available_count(), 0);
    assert_eq!(pool.in_use_count(), 0);
}

#[test]
fn ordered_packet_burst_keeps_explicit_submission_order() {
    let Some(gpu) = try_init_gpu() else { return };
    let buffer = gpu
        .create_buffer(&BufferDescriptor::labeled(
            "ordered packet stress target",
            4,
            BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
        ))
        .expect("create packet stress buffer");
    let packets = (0..256_u32)
        .map(|value| {
            let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
                label: Some("ordered packet stress"),
            });
            encoder.write_buffer(&buffer, 0, &value.to_le_bytes());
            encoder.finish()
        })
        .collect::<Vec<_>>();

    let submission = gpu.submit_ordered(packets).expect("submit packet burst");
    let bytes = pollster::block_on(gpu.read_buffer(&buffer, 0..4, Some(submission))).expect("read packet burst result");
    assert_eq!(u32::from_le_bytes(bytes.try_into().unwrap()), 255);
}
