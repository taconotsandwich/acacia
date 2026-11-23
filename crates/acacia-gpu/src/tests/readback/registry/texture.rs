use super::*;
use crate::api::{TexelCopyTextureInfo, TextureDescriptor};
use crate::test_helpers::try_init_gpu;
use crate::{
    Extent3d, MemoryIntent, Origin3d, TexelCopyBufferLayout, TextureAspect, TextureDimension,
    TextureFormat, TextureUsages,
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
        .create_texture_with_memory(
            &TextureDescriptor {
                label: Some("readback source"),
                size,
                format,
                usage: TextureUsages::COPY_SRC | TextureUsages::COPY_DST,
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                view_formats: &[],
            },
            MemoryIntent::GpuOnly,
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
        TexelCopyBufferLayout {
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
fn poll_until_finished(
    registry: &mut ReadbackRegistry,
    gpu: &GpuDevice,
    handle: ReadbackHandle,
) -> ReadbackStatus {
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
    assert_eq!(registry.image_size(handle), Some((WIDTH, HEIGHT)));
    assert!(
        !registry.attach_texture(handle, &gpu, &texture, (WIDTH, HEIGHT), false),
        "a request takes one texture"
    );

    assert_eq!(
        poll_until_finished(&mut registry, &gpu, handle),
        ReadbackStatus::Done
    );
    assert_eq!(registry.get_data(handle), Some(pixels.as_slice()));
}

#[test]
fn an_attached_bgra_texture_reads_back_as_rgba() {
    let Some(gpu) = try_init_gpu() else { return };
    let bgra = pixels();
    let texture = texture_with(&gpu, TextureFormat::Bgra8Unorm, &bgra);
    let mut registry = ReadbackRegistry::new();
    let handle = registry.request_pending();

    assert!(registry.attach_texture(handle, &gpu, &texture, (WIDTH, HEIGHT), true));

    assert_eq!(
        poll_until_finished(&mut registry, &gpu, handle),
        ReadbackStatus::Done
    );
    let rgba: Vec<u8> = bgra
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|&[b, g, r, a]| [r, g, b, a])
        .collect();
    assert_eq!(registry.get_data(handle), Some(rgba.as_slice()));
}

#[test]
fn a_texture_attaches_only_to_a_pending_request() {
    let Some(gpu) = try_init_gpu() else { return };
    let texture = texture_with(&gpu, TextureFormat::Rgba8Unorm, &pixels());
    let mut registry = ReadbackRegistry::new();
    let done = registry.request_buffer(&[1]);
    let failed = registry.request_pending();
    registry.fail(failed);

    assert!(!registry.attach_texture(done, &gpu, &texture, (WIDTH, HEIGHT), false));
    assert!(!registry.attach_texture(failed, &gpu, &texture, (WIDTH, HEIGHT), false));
    assert_eq!(registry.image_size(done), None);
    assert_eq!(registry.status(failed), Some(ReadbackStatus::Error));
}
