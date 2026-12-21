use acacia_ffi_abi::out_value;
use acacia_image::{ATEX_MAGIC, ATEX_VERSION, ImageFormat};
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;

use super::*;
use crate::texture::acacia_runtime_texture_destroy;

/// A 4x2 image whose top row is red and bottom row blue.
const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];

fn rows() -> Vec<u8> {
    [RED.repeat(4), BLUE.repeat(4)].concat()
}

/// An ATEX texture of `format`, `width` x `height`, with one level holding
/// `data`.
fn atex(format: ImageFormat, width: u32, height: u32, data: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(ATEX_MAGIC);
    bytes.extend_from_slice(&ATEX_VERSION.to_le_bytes());
    bytes.extend_from_slice(&width.to_le_bytes());
    bytes.extend_from_slice(&height.to_le_bytes());
    bytes.extend_from_slice(&format.stable_id().to_le_bytes());
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&(data.len() as u32).to_le_bytes());
    bytes.extend_from_slice(data);
    bytes
}

/// The 4x2 image as a 24-bit bottom-up BMP: rows of 12 bytes need no padding.
fn bmp() -> Vec<u8> {
    let pixels: Vec<u8> = [BLUE, RED]
        .iter()
        .flat_map(|[r, g, b, _]| [*b, *g, *r].repeat(4))
        .collect();
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"BM");
    bytes.extend_from_slice(&(54 + pixels.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&54u32.to_le_bytes());
    bytes.extend_from_slice(&40u32.to_le_bytes());
    bytes.extend_from_slice(&4i32.to_le_bytes());
    bytes.extend_from_slice(&2i32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&24u16.to_le_bytes());
    bytes.extend_from_slice(&[0; 24]);
    bytes.extend_from_slice(&pixels);
    bytes
}

fn create(bytes: &[u8], srgb: u8) -> (StatusCode, u64) {
    out_value(|out| {
        // SAFETY: `bytes` is `bytes.len()` readable bytes.
        unsafe { acacia_runtime_texture_create_from_image(bytes.as_ptr(), bytes.len() as i32, srgb, out) }
    })
}

fn texture_world() -> World {
    let mut world = World::new();
    world.insert_resource(RuntimeTextureRegistry::new());
    world
}

#[test]
fn an_image_becomes_a_texture_of_its_size_and_pixels_awaiting_a_gpu() {
    let mut world = texture_world();
    enter_world(&mut world, |scope| {
        let bytes = atex(ImageFormat::Rgba8, 4, 2, &rows());
        for (srgb, format) in [(1, TextureFormat::Rgba8UnormSrgb), (0, TextureFormat::Rgba8Unorm)] {
            let (status, handle) = create(&bytes, srgb);
            assert_eq!(status, StatusCode::Ok);
            scope.with_mut(|world| {
                let registry = world.resource::<RuntimeTextureRegistry>();
                let texture = registry
                    .get(Handle::from_bits(handle).unwrap_or(Handle::PLACEHOLDER))
                    .expect("the handle names the new texture");
                assert_eq!((texture.width, texture.height), (4, 2));
                assert_eq!(texture.format, format);
                let state = acacia_gpu::engine::RuntimeTextureState::of(texture);
                assert_eq!(state.cpu_buffer, rows());
                assert!(state.gpu_dirty, "the pixels wait for a GPU to upload to");
                assert_eq!(state.gpu_texture, None);
            });
            assert_eq!(acacia_runtime_texture_destroy(handle), StatusCode::Ok);
        }
    })
    .expect("no world is bound");
}

#[test]
fn a_source_image_needs_the_runtime_codecs() {
    let bytes = bmp();
    let codecs = !matches!(acacia_image::decode_image(&bytes), Err(ImageDecodeError::NoCodecs));
    let mut world = texture_world();
    enter_world(&mut world, |scope| {
        let (status, handle) = create(&bytes, 1);
        if codecs {
            assert_eq!(status, StatusCode::Ok);
            scope.with_mut(|world| {
                let registry = world.resource::<RuntimeTextureRegistry>();
                let pixels = registry.get_pixels(Handle::from_bits(handle).unwrap_or(Handle::PLACEHOLDER));
                assert_eq!(pixels, Some(rows().as_slice()));
            });
        } else {
            assert_eq!(status, StatusCode::Unsupported);
            assert_eq!(handle, 0);
            let message = peek_last_error();
            assert!(message.starts_with("data: "), "{message}");
            assert!(message.contains("runtime image codecs"), "{message}");
        }
    })
    .expect("no world is bound");
}

#[test]
fn bytes_that_decode_to_no_image_are_refused() {
    let mut world = texture_world();
    enter_world(&mut world, |_| {
        let compressed = atex(ImageFormat::Bc7, 4, 4, &[0; 16]);
        assert_eq!(create(&compressed, 1), (StatusCode::InvalidArgument, 0));
        let message = peek_last_error();
        assert!(message.starts_with("data: "), "{message}");
        assert!(message.contains("block-compressed"), "{message}");

        let mut truncated = atex(ImageFormat::Rgba8, 4, 2, &rows());
        truncated.pop();
        assert_eq!(create(&truncated, 1), (StatusCode::InvalidArgument, 0));
        assert!(peek_last_error().contains("truncated"), "{}", peek_last_error());

        let bytes = atex(ImageFormat::Rgba8, 4, 2, &rows());
        // SAFETY: a null output is refused before anything is read.
        let status =
            unsafe { acacia_runtime_texture_create_from_image(bytes.as_ptr(), bytes.len() as i32, 1, Out::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_handle: null pointer");

        // SAFETY: a null buffer with a length is refused before it is read.
        let (status, _) =
            out_value(|out| unsafe { acacia_runtime_texture_create_from_image(std::ptr::null(), 4, 1, out) });
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "data: null pointer with length 4");
    })
    .expect("no world is bound");
}

#[test]
fn creating_from_an_image_without_a_world_is_an_internal_error() {
    let bytes = atex(ImageFormat::Rgba8, 4, 2, &rows());
    assert_eq!(create(&bytes, 1), (StatusCode::InternalError, 0));
    assert_eq!(peek_last_error(), "no world pointer set");
}
