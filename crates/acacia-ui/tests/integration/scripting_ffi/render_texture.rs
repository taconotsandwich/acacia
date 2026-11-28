use super::*;
use acacia_ui_ffi::{acacia_ui_element_render_texture_set, acacia_ui_element_texture_set};

/// [`setup`] with a render texture to show, returning its handle bits.
fn texture_world() -> (World, u64) {
    let mut world = setup();
    let mut registry = acacia_gpu::RenderTextureRegistry::new();
    let texture = registry
        .create(4, 2, acacia_gpu::RenderTextureFormat::Default)
        .expect("a render texture with area is created")
        .to_bits();
    world.insert_resource(registry);
    (world, texture)
}

fn show(
    canvas: acacia_core::Entity,
    element: acacia_ui_api::UiElementId,
    texture: u64,
) -> StatusCode {
    acacia_ui_element_render_texture_set(
        FfiEntity::from(canvas),
        element.slot,
        element.generation,
        texture,
    )
}

fn shown(
    world: &World,
    canvas: acacia_core::Entity,
    element: acacia_ui_api::UiElementId,
) -> Option<acacia_ui_mount::UiElementImage> {
    world
        .get_resource::<acacia_ui_mount::UiElementImages>()
        .and_then(|images| images.image(canvas, element))
}

#[test]
fn element_render_texture_set_shows_a_texture_until_zero_clears_it() {
    let (mut world, texture) = texture_world();
    enter_world(&mut world, |scope| {
        let (canvas, _, element) = scope.with_mut(mount_test_document);
        assert_eq!(show(canvas, element, texture), StatusCode::Ok);
        scope.with_mut(|world| {
            assert_eq!(
                shown(world, canvas, element),
                Some(acacia_ui_mount::UiElementImage::RenderTexture(texture))
            );
        });

        assert_eq!(show(canvas, element, 0), StatusCode::Ok);
        scope.with_mut(|world| assert_eq!(shown(world, canvas, element), None));
    })
    .expect("no world is bound");
}

#[test]
fn element_render_texture_set_refuses_what_it_cannot_show() {
    let (mut world, texture) = texture_world();
    enter_world(&mut world, |scope| {
        let (canvas, _, element) = scope.with_mut(mount_test_document);
        let stale = acacia_ui_api::UiElementId::new(element.slot, element.generation + 1);
        let plain = scope.with_mut(|world| world.spawn());
        for (target, element, bits, why) in [
            (
                canvas,
                element,
                texture ^ (1 << 40),
                "a texture nothing registered",
            ),
            (canvas, stale, texture, "an element of an earlier mount"),
        ] {
            assert_eq!(
                show(target, element, bits),
                StatusCode::InvalidArgument,
                "{why}"
            );
        }
        assert_eq!(
            show(plain, element, texture),
            StatusCode::ComponentNotFound,
            "only an element of a canvas shows a texture"
        );
        scope.with_mut(|world| assert_eq!(shown(world, canvas, element), None));
    })
    .expect("no world is bound");
}

#[test]
fn element_render_texture_set_without_a_world_is_an_internal_error() {
    assert_eq!(
        show(
            acacia_core::Entity::new(1, 1),
            acacia_ui_api::UiElementId::new(1, 1),
            0
        ),
        StatusCode::InternalError
    );
}

/// [`setup`] with an empty runtime texture registry.
fn runtime_texture_world() -> World {
    let mut world = setup();
    world.insert_resource(acacia_gpu::Tex2DRegistry::new());
    world
}

/// A 4x2 runtime texture of `format`, backed by a stand-in GPU texture when
/// `uploaded`: nothing here draws, so none has to exist.
fn runtime_texture(
    world: &mut World,
    format: acacia_gpu::RuntimeTextureFormat,
    uploaded: bool,
) -> u64 {
    let registry = world.resource_mut::<acacia_gpu::Tex2DRegistry>();
    let handle = registry
        .create(4, 2, format)
        .expect("a texture with area is created");
    if uploaded {
        registry
            .get_mut(handle)
            .expect("the texture was just created")
            .gpu_texture = Some(acacia_gpu::TextureHandle::from_bits(7));
    }
    handle.to_bits()
}

fn show_texture(
    canvas: acacia_core::Entity,
    element: acacia_ui_api::UiElementId,
    texture: u64,
) -> StatusCode {
    acacia_ui_element_texture_set(
        FfiEntity::from(canvas),
        element.slot,
        element.generation,
        texture,
    )
}

#[test]
fn element_texture_set_shows_an_uploaded_texture_until_zero_clears_it() {
    let mut world = runtime_texture_world();
    let texture = runtime_texture(
        &mut world,
        acacia_gpu::RuntimeTextureFormat::RGBA8Srgb,
        true,
    );
    enter_world(&mut world, |scope| {
        let (canvas, _, element) = scope.with_mut(mount_test_document);
        assert_eq!(show_texture(canvas, element, texture), StatusCode::Ok);
        scope.with_mut(|world| {
            assert_eq!(
                shown(world, canvas, element),
                Some(acacia_ui_mount::UiElementImage::Texture(texture))
            );
        });

        assert_eq!(show_texture(canvas, element, 0), StatusCode::Ok);
        scope.with_mut(|world| assert_eq!(shown(world, canvas, element), None));
    })
    .expect("no world is bound");
}

#[test]
fn element_texture_set_refuses_what_it_cannot_show() {
    use acacia_gpu::RuntimeTextureFormat::{RGBA8, RGBA8Srgb};
    use acacia_scripting_core::error_buffer::peek_last_error;

    let mut world = runtime_texture_world();
    let texture = runtime_texture(&mut world, RGBA8Srgb, true);
    let linear = runtime_texture(&mut world, RGBA8, true);
    let pending = runtime_texture(&mut world, RGBA8Srgb, false);
    enter_world(&mut world, |scope| {
        let (canvas, _, element) = scope.with_mut(mount_test_document);
        for (bits, why) in [
            (texture ^ (1 << 40), "no texture has this handle"),
            (linear, "or an RGBA8Srgb texture, can be shown"),
            (pending, "the texture has no GPU texture yet"),
        ] {
            assert_eq!(
                show_texture(canvas, element, bits),
                StatusCode::InvalidArgument
            );
            let message = peek_last_error();
            assert!(message.contains(why), "{message}");
        }
        let plain = scope.with_mut(|world| world.spawn());
        assert_eq!(
            show_texture(plain, element, texture),
            StatusCode::ComponentNotFound,
            "only an element of a canvas shows a texture"
        );
        scope.with_mut(|world| assert_eq!(shown(world, canvas, element), None));
    })
    .expect("no world is bound");
}

#[test]
fn element_texture_set_without_a_world_is_an_internal_error() {
    assert_eq!(
        show_texture(
            acacia_core::Entity::new(1, 1),
            acacia_ui_api::UiElementId::new(1, 1),
            0
        ),
        StatusCode::InternalError
    );
}

#[test]
fn an_image_decoded_on_a_gpu_is_shown_at_once() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut world = runtime_texture_world();
    world.insert_resource(acacia_gpu::TextureStore::new());
    world.insert_resource(gpu);
    // A 1x1 RGBA8 ATEX texture.
    let mut image = acacia_image::ATEX_MAGIC.to_vec();
    for word in [
        acacia_image::ATEX_V1,
        1,
        1,
        acacia_image::ImageFormat::Rgba8.stable_id(),
        1,
        4,
    ] {
        image.extend_from_slice(&word.to_le_bytes());
    }
    image.extend_from_slice(&[255, 0, 0, 255]);
    enter_world(&mut world, |scope| {
        let (canvas, _, element) = scope.with_mut(mount_test_document);
        let (status, texture) = acacia_scripting_core::abi::out_value(|out| {
            // SAFETY: `image` is `image.len()` readable bytes.
            unsafe {
                acacia_rendering_ffi::texture::acacia_texture2d_create_from_image(
                    image.as_ptr(),
                    image.len() as i32,
                    1,
                    out,
                )
            }
        });
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(show_texture(canvas, element, texture), StatusCode::Ok);
        scope.with_mut(|world| {
            assert_eq!(
                shown(world, canvas, element),
                Some(acacia_ui_mount::UiElementImage::Texture(texture))
            );
        });
    })
    .expect("no world is bound");
}
