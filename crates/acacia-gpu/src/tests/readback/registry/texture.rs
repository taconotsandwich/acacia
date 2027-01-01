use super::*;
use crate::api::TexelCopyTextureInfo;
use crate::test_helpers::try_init_gpu;
use acacia_rhi::{
    BufferDataLayout, Extent3d, Origin3d, TextureAspect, TextureDescriptor, TextureDimension, TextureFormat,
    TextureUsages,
};

const WIDTH: u32 = 3;
const HEIGHT: u32 = 2;

/// A `WIDTH` x `HEIGHT` texture of `format` holding `pixels`, row by row.
fn texture_with(gpu: &GpuDevice, format: TextureFormat, pixels: &[u8]) -> Texture {
    let size = Extent3d {
        width: WIDTH,
        height: HEIGHT,
        depth_or_array_layers: 1,
    };
    let texture = gpu
        .create_texture(
            &TextureDescriptor::new(
                size,
                TextureDimension::D2,
                format,
                TextureUsages::COPY_SRC | TextureUsages::COPY_DST,
            )
            .with_label("readback source"),
        )
        .unwrap();
    gpu.write_texture(
        TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: Origin3d::default(),
            aspect: TextureAspect::All,
        },
        pixels,
        BufferDataLayout {
            offset: 0,
            bytes_per_row: Some(WIDTH * 4),
            rows_per_image: Some(HEIGHT),
        },
        size,
    )
    .unwrap();
    texture
}

/// Poll `handle` until its worker finishes or a generous deadline passes.
fn poll_until_finished(registry: &mut ReadbackRegistry, gpu: &GpuDevice, handle: ReadbackHandle) -> ReadbackStatus {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        let status = registry.poll(handle, Some(gpu)).unwrap();
        if status != ReadbackStatus::Pending || std::time::Instant::now() >= deadline {
            return status;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

fn pixels() -> Vec<u8> {
    (0..WIDTH * HEIGHT * 4).map(|byte| byte as u8 * 7).collect()
}

#[test]
fn an_attached_rgba_texture_reads_back_as_tight_rows_of_its_size() {
    let Some(gpu) = try_init_gpu() else { return };
    let pixels = pixels();
    let texture = texture_with(&gpu, TextureFormat::Rgba8Unorm, &pixels);
    let mut registry = ReadbackRegistry::new();
    let handle = registry.request_pending();

    assert!(registry.attach_texture(handle, &gpu, &texture, (WIDTH, HEIGHT), false));
    assert_eq!(registry.image_size(handle), Ok((WIDTH, HEIGHT)));
    assert!(
        !registry.attach_texture(handle, &gpu, &texture, (WIDTH, HEIGHT), false),
        "a request takes one texture"
    );

    assert_eq!(poll_until_finished(&mut registry, &gpu, handle), ReadbackStatus::Done);
    assert_eq!(registry.get_data(handle), Ok(pixels.as_slice()));
}

#[test]
fn an_attached_bgra_texture_reads_back_as_rgba() {
    let Some(gpu) = try_init_gpu() else { return };
    let bgra = pixels();
    let texture = texture_with(&gpu, TextureFormat::Bgra8Unorm, &bgra);
    let mut registry = ReadbackRegistry::new();
    let handle = registry.request_pending();

    assert!(registry.attach_texture(handle, &gpu, &texture, (WIDTH, HEIGHT), true));

    assert_eq!(poll_until_finished(&mut registry, &gpu, handle), ReadbackStatus::Done);
    let rgba: Vec<u8> = bgra
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|&[b, g, r, a]| [r, g, b, a])
        .collect();
    assert_eq!(registry.get_data(handle), Ok(rgba.as_slice()));
}

#[test]
fn a_texture_attaches_only_to_a_pending_request() {
    let Some(gpu) = try_init_gpu() else { return };
    let texture = texture_with(&gpu, TextureFormat::Rgba8Unorm, &pixels());
    let mut registry = ReadbackRegistry::new();
    let done = registry.request_buffer(&[1]);
    let failed = registry.request_pending();
    registry.fail(failed, ReadbackError::GpuFailure);

    assert!(!registry.attach_texture(done, &gpu, &texture, (WIDTH, HEIGHT), false));
    assert!(!registry.attach_texture(failed, &gpu, &texture, (WIDTH, HEIGHT), false));
    assert_eq!(registry.image_size(done), Err(ReadbackError::NotReady));
    assert_eq!(
        registry.status(failed),
        Some(ReadbackStatus::Failed(ReadbackError::GpuFailure))
    );
}

#[test]
fn queued_render_texture_readback_reads_rgba8_and_rgba16f_textures() {
    use crate::readback::{TextureReadbackQueue, execute_texture_readbacks};
    use crate::runtime_render_texture::RuntimeRenderTextureRegistry;
    use crate::texture_format::TextureFormat as GpuTexFormat;
    use crate::texture_store::TextureStore;

    let Some(gpu) = try_init_gpu() else { return };
    let mut registry = ReadbackRegistry::new();
    let mut rt_registry = RuntimeRenderTextureRegistry::new();
    let mut textures = TextureStore::new();
    let mut queue = TextureReadbackQueue::new();

    let rgba8_pixels = pixels();
    let rt8 = rt_registry
        .create_with_gpu(WIDTH, HEIGHT, GpuTexFormat::Rgba8UnormSrgb, &gpu, &mut textures)
        .unwrap();
    let color8 = crate::engine::RuntimeRenderTextureState::of(rt_registry.get(rt8).unwrap())
        .color_texture
        .unwrap();
    gpu.write_texture(
        TexelCopyTextureInfo {
            texture: textures.texture(color8).unwrap(),
            mip_level: 0,
            origin: Origin3d::default(),
            aspect: TextureAspect::All,
        },
        &rgba8_pixels,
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
    .unwrap();
    let h8 = registry.request_pending();
    queue.enqueue_registry(rt8, h8);
    let script8 = queue.enqueue(rt8);

    let rgba16f_pixels: Vec<u8> = (0..WIDTH * HEIGHT * 8).map(|i| (i as u8).wrapping_mul(11)).collect();
    let rt16 = rt_registry
        .create_with_gpu(WIDTH, HEIGHT, GpuTexFormat::Rgba16Float, &gpu, &mut textures)
        .unwrap();
    let color16 = crate::engine::RuntimeRenderTextureState::of(rt_registry.get(rt16).unwrap())
        .color_texture
        .unwrap();
    gpu.write_texture(
        TexelCopyTextureInfo {
            texture: textures.texture(color16).unwrap(),
            mip_level: 0,
            origin: Origin3d::default(),
            aspect: TextureAspect::All,
        },
        &rgba16f_pixels,
        BufferDataLayout {
            offset: 0,
            bytes_per_row: Some(WIDTH * 8),
            rows_per_image: Some(HEIGHT),
        },
        Extent3d {
            width: WIDTH,
            height: HEIGHT,
            depth_or_array_layers: 1,
        },
    )
    .unwrap();
    let h16 = registry.request_pending();
    queue.enqueue_registry(rt16, h16);

    execute_texture_readbacks(&mut queue, &mut rt_registry, Some(&mut registry), &gpu, &mut textures);
    assert_eq!(poll_until_finished(&mut registry, &gpu, h8), ReadbackStatus::Done);
    assert_eq!(registry.get_data(h8), Ok(rgba8_pixels.as_slice()));
    assert_eq!(poll_until_finished(&mut registry, &gpu, h16), ReadbackStatus::Done);
    assert_eq!(registry.get_data(h16), Ok(rgba16f_pixels.as_slice()));

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !script8.done() && script8.error().is_none() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(script8.done());
    assert!(script8.error().is_none());
    assert_eq!(script8.get_data(), Ok(rgba8_pixels.clone()));
    let mut out = vec![0xAB; 3];
    assert_eq!(script8.get_data_into(&mut out), Ok(rgba8_pixels.len()));
    assert_eq!(out, rgba8_pixels, "the bytes replace what the vector held");
}

#[test]
fn queued_render_texture_readback_fails_for_a_destroyed_render_texture() {
    use crate::readback::{TextureReadbackQueue, execute_texture_readbacks};
    use crate::runtime_render_texture::RuntimeRenderTextureRegistry;
    use crate::texture_format::TextureFormat as GpuTexFormat;
    use crate::texture_store::TextureStore;

    let gpu = crate::test_helpers::backend::Fixture::new().gpu;
    let mut rt_registry = RuntimeRenderTextureRegistry::new();
    let mut textures = TextureStore::new();
    let mut queue = TextureReadbackQueue::new();
    let handle = rt_registry.create(WIDTH, HEIGHT, GpuTexFormat::Rgba8UnormSrgb).unwrap();
    assert!(rt_registry.destroy(handle));

    let request = queue.enqueue(handle);
    execute_texture_readbacks(&mut queue, &mut rt_registry, None, &gpu, &mut textures);
    assert_eq!(request.error(), Some(ReadbackError::SourceDestroyed));
    assert!(!request.done());
}

#[test]
fn queued_render_texture_readback_waits_for_the_host_and_runs_before_release() {
    use acacia_app::app::App;

    use crate::plugin::GpuPlugin;
    use crate::readback::TextureReadbackQueue;
    use crate::runtime_render_texture::RuntimeRenderTextureRegistry;
    use crate::texture_format::TextureFormat as GpuTexFormat;
    use crate::texture_store::TextureStore;

    let Some(gpu) = try_init_gpu() else { return };
    let mut app = App::new();
    GpuPlugin::insert_device(&mut app, gpu.clone());
    let expected = pixels();
    let handle = {
        let (handle, color_id) = {
            let mut textures = app.world.remove_resource::<TextureStore>().unwrap();
            let result = {
                let mut rt_registry = app.world.resource_mut::<RuntimeRenderTextureRegistry>();
                let handle = rt_registry
                    .create_with_gpu(WIDTH, HEIGHT, GpuTexFormat::Rgba8UnormSrgb, &gpu, &mut textures)
                    .unwrap();
                let color_id = crate::engine::RuntimeRenderTextureState::of(rt_registry.get(handle).unwrap())
                    .color_texture
                    .unwrap();
                (handle, color_id)
            };
            app.world.insert_resource(textures);
            result
        };
        let textures = app.world.resource::<TextureStore>();
        let color_tex = textures.texture(color_id).unwrap();
        gpu.write_texture(
            TexelCopyTextureInfo {
                texture: color_tex,
                mip_level: 0,
                origin: Origin3d::default(),
                aspect: TextureAspect::All,
            },
            &expected,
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
        .unwrap();
        handle
    };

    let request = app.world.resource_mut::<TextureReadbackQueue>().enqueue(handle);
    app.world
        .resource::<RuntimeRenderTextureRegistry>()
        .dropped_handles()
        .push(handle);
    assert_eq!(app.world.resource::<TextureReadbackQueue>().len(), 1);
    assert!(!request.done());
    assert_eq!(request.error(), None);

    app.update();

    assert!(app.world.resource::<TextureReadbackQueue>().is_empty());
    assert!(
        app.world
            .resource::<RuntimeRenderTextureRegistry>()
            .get(handle)
            .is_none()
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !request.done() && request.error().is_none() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(request.done());
    assert_eq!(request.error(), None);
    assert_eq!(request.get_data(), Ok(expected));
}

#[test]
fn queued_readback_makes_no_gpu_submission_before_host_executes() {
    use crate::readback::{TextureReadbackQueue, execute_texture_readbacks};
    use crate::runtime_render_texture::RuntimeRenderTextureRegistry;
    use crate::test_helpers::backend::Fixture;
    use crate::texture_format::TextureFormat as GpuTexFormat;
    use crate::texture_store::TextureStore;

    let fixture = Fixture::with_resources();
    fixture.raw.state().map_bytes = vec![0; (256 * HEIGHT) as usize];
    let mut rt_registry = RuntimeRenderTextureRegistry::new();
    let mut textures = TextureStore::new();
    let handle = rt_registry
        .create_with_gpu(WIDTH, HEIGHT, GpuTexFormat::Rgba8UnormSrgb, &fixture.gpu, &mut textures)
        .unwrap();
    let before = fixture.raw.state().submissions.len();

    let mut queue = TextureReadbackQueue::new();
    let request = queue.enqueue(handle);

    assert_eq!(fixture.raw.state().submissions.len(), before);
    assert!(!request.done());
    assert_eq!(request.error(), None);

    execute_texture_readbacks(&mut queue, &mut rt_registry, None, &fixture.gpu, &mut textures);

    assert!(queue.is_empty());
    assert_eq!(fixture.raw.state().submissions.len(), before + 1);
}

#[test]
fn queued_readback_of_new_render_texture_creates_target_and_returns_bytes() {
    use acacia_app::app::App;

    use crate::plugin::GpuPlugin;
    use crate::readback::TextureReadbackQueue;
    use crate::runtime_render_texture::RuntimeRenderTextureRegistry;
    use crate::texture_format::TextureFormat as GpuTexFormat;

    let Some(gpu) = try_init_gpu() else { return };
    let mut app = App::new();
    GpuPlugin::insert_device(&mut app, gpu);
    let handle = app
        .world
        .resource_mut::<RuntimeRenderTextureRegistry>()
        .create(WIDTH, HEIGHT, GpuTexFormat::Rgba8UnormSrgb)
        .unwrap();
    assert!(
        crate::engine::RuntimeRenderTextureState::of(
            app.world
                .resource::<RuntimeRenderTextureRegistry>()
                .get(handle)
                .unwrap()
        )
        .gpu_backing
        .is_none()
    );

    let request = app.world.resource_mut::<TextureReadbackQueue>().enqueue(handle);
    assert!(!request.done());
    assert_eq!(request.error(), None);

    app.update();

    assert!(
        crate::engine::RuntimeRenderTextureState::of(
            app.world
                .resource::<RuntimeRenderTextureRegistry>()
                .get(handle)
                .unwrap()
        )
        .gpu_backing
        .is_some()
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !request.done() && request.error().is_none() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(request.done());
    assert_eq!(request.error(), None);
    assert_eq!(
        request.get_data().map(|bytes| bytes.len()),
        Ok((WIDTH * HEIGHT * 4) as usize)
    );
}

#[test]
fn queued_readback_fails_dead_and_multisampled_handles_without_submitting() {
    use crate::readback::{TextureReadbackQueue, execute_texture_readbacks};
    use crate::runtime_render_texture::RuntimeRenderTextureRegistry;
    use crate::test_helpers::backend::Fixture;
    use crate::texture_format::TextureFormat as GpuTexFormat;
    use crate::texture_store::TextureStore;

    let fixture = Fixture::with_resources();
    fixture.raw.state().map_bytes = vec![0; (256 * HEIGHT) as usize];
    let mut rt_registry = RuntimeRenderTextureRegistry::new();
    let mut textures = TextureStore::new();
    let dead = rt_registry.create(WIDTH, HEIGHT, GpuTexFormat::Rgba8UnormSrgb).unwrap();
    assert!(rt_registry.destroy(dead));
    let msaa = rt_registry
        .create_checked(WIDTH, HEIGHT, GpuTexFormat::Rgba8UnormSrgb, 4)
        .unwrap();
    let before = fixture.raw.state().submissions.len();

    let mut queue = TextureReadbackQueue::new();
    let dead_request = queue.enqueue(dead);
    let msaa_request = queue.enqueue(msaa);
    execute_texture_readbacks(&mut queue, &mut rt_registry, None, &fixture.gpu, &mut textures);

    assert_eq!(fixture.raw.state().submissions.len(), before);
    assert_eq!(dead_request.error(), Some(ReadbackError::SourceDestroyed));
    assert!(!dead_request.done());
    assert_eq!(msaa_request.error(), Some(ReadbackError::MultisampledTexture));
    assert!(!msaa_request.done());
    assert!(
        crate::engine::RuntimeRenderTextureState::of(rt_registry.get(msaa).unwrap())
            .gpu_backing
            .is_none()
    );
}

#[test]
fn queued_registry_texture_readback_skips_released_handles_and_fails_dead_ones() {
    use crate::readback::{ReadbackRegistry, ReadbackStatus, TextureReadbackQueue, execute_texture_readbacks};
    use crate::runtime_render_texture::RuntimeRenderTextureRegistry;
    use crate::test_helpers::backend::Fixture;
    use crate::texture_format::TextureFormat as GpuTexFormat;
    use crate::texture_store::TextureStore;

    let fixture = Fixture::with_resources();
    fixture.raw.state().map_bytes = vec![0; (256 * HEIGHT) as usize];
    let mut rt_registry = RuntimeRenderTextureRegistry::new();
    let mut textures = TextureStore::new();
    let mut readbacks = ReadbackRegistry::new();
    let live = rt_registry
        .create_with_gpu(WIDTH, HEIGHT, GpuTexFormat::Rgba8UnormSrgb, &fixture.gpu, &mut textures)
        .unwrap();
    let dead = rt_registry.create(WIDTH, HEIGHT, GpuTexFormat::Rgba8UnormSrgb).unwrap();
    assert!(rt_registry.destroy(dead));

    let released_slot = readbacks.request_pending();
    let live_slot = readbacks.request_pending();
    let dead_slot = readbacks.request_pending();
    assert!(readbacks.release(released_slot));

    let before = fixture.raw.state().submissions.len();
    let mut queue = TextureReadbackQueue::new();
    queue.enqueue_registry(live, released_slot);
    queue.enqueue_registry(live, live_slot);
    queue.enqueue_registry(dead, dead_slot);

    assert_eq!(fixture.raw.state().submissions.len(), before);
    execute_texture_readbacks(
        &mut queue,
        &mut rt_registry,
        Some(&mut readbacks),
        &fixture.gpu,
        &mut textures,
    );

    assert!(queue.is_empty());
    assert_eq!(
        fixture.raw.state().submissions.len(),
        before + 1,
        "only the live pending registry slot must submit a copy"
    );
    assert_eq!(readbacks.status(released_slot), None);
    assert_eq!(
        readbacks.status(dead_slot),
        Some(ReadbackStatus::Failed(ReadbackError::SourceDestroyed))
    );
}

#[cfg(feature = "compute")]
#[test]
fn queued_buffer_readbacks_skip_dropped_and_released_handles_and_fail_dead_ones() {
    use crate::buffer_store::BufferStore;
    use crate::compute_buffer::ComputeBufferRegistry;
    use crate::readback::{BufferReadbackQueue, ReadbackRegistry, ReadbackStatus, execute_buffer_readbacks};
    use crate::test_helpers::backend::Fixture;

    let fixture = Fixture::with_resources();
    fixture.raw.state().map_bytes = vec![1, 2, 3, 4];
    let mut compute_buffers = ComputeBufferRegistry::new();
    let mut buffers = BufferStore::new();
    let mut readbacks = ReadbackRegistry::new();
    let live = compute_buffers.create(4, 1).unwrap();
    assert_eq!(compute_buffers.set_data(live, &[1, 2, 3, 4]), Ok(()));
    assert!(
        compute_buffers
            .ensure_gpu_buffer(live, &fixture.gpu, &mut buffers)
            .is_some()
    );
    let dead = compute_buffers.create(4, 1).unwrap();
    assert!(compute_buffers.destroy(dead));

    let released_slot = readbacks.request_pending();
    let live_slot = readbacks.request_pending();
    let dead_slot = readbacks.request_pending();
    assert!(readbacks.release(released_slot));

    let before = fixture.raw.state().submissions.len();
    let mut queue = BufferReadbackQueue::new();
    let script_live = queue.enqueue(live);
    let script_dead = queue.enqueue(dead);
    let dropped_script = queue.enqueue(live);
    drop(dropped_script);
    queue.enqueue_registry(live, released_slot);
    queue.enqueue_registry(live, live_slot);
    queue.enqueue_registry(dead, dead_slot);

    assert_eq!(fixture.raw.state().submissions.len(), before);
    assert!(!script_live.done());
    assert_eq!(script_live.error(), None);

    execute_buffer_readbacks(
        &mut queue,
        &mut compute_buffers,
        Some(&mut readbacks),
        &fixture.gpu,
        &mut buffers,
    );

    assert!(queue.is_empty());
    assert_eq!(
        fixture.raw.state().submissions.len(),
        before + 2,
        "only the two live requests (script + registry) must submit a copy"
    );
    assert_eq!(script_dead.error(), Some(ReadbackError::SourceDestroyed));
    assert_eq!(readbacks.status(released_slot), None);
    assert_eq!(
        readbacks.status(dead_slot),
        Some(ReadbackStatus::Failed(ReadbackError::SourceDestroyed))
    );
}
