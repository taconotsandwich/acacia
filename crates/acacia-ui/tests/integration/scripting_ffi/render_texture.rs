use super::*;
use acacia_core::engine::EntityBits;
use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
use acacia_ui_ffi::ffi_types::FfiUIImage;
use acacia_ui_ffi::{acacia_ui_element_image_get, acacia_ui_element_image_set};
use acacia_ui_mount::{UIImage, ui_element_image_system};
use acacia_ui_paint::{UIDynamicImageSources, UIDynamicSourceId};
use std::sync::atomic::{AtomicUsize, Ordering};
use tracing_subscriber::layer::{Context, SubscriberExt};

#[cfg(feature = "rendering2d")]
mod sprite;

/// [`setup`] with a render texture to show, returning its handle bits.
fn texture_world() -> (World, u64) {
    let mut world = setup();
    let mut registry = acacia_gpu::RuntimeRenderTextureRegistry::new();
    let texture = registry
        .create(4, 2, acacia_gpu::TextureFormat::Rgba8UnormSrgb)
        .expect("a render texture with area is created")
        .value();
    world.insert_resource(registry);
    (world, texture)
}

/// The bytes a script hands over for the texture `parts` names.
fn texture_bytes(parts: TextureRefParts) -> FfiUIImage {
    FfiUIImage {
        sprite: [0; 16],
        texture: texture_ref_from_parts(parts).into(),
    }
}

fn set(canvas: acacia_core::Entity, element: acacia_core::Entity, image: FfiUIImage) -> StatusCode {
    acacia_ui_element_image_set(FfiEntity::from(canvas), FfiEntity::from(element), Some(&image))
}

/// What a script reads back as the image of `element`.
fn get(canvas: acacia_core::Entity, element: acacia_core::Entity) -> FfiUIImage {
    let mut image = texture_bytes(TextureRefParts::RuntimeRenderTexture(u64::MAX));
    assert_eq!(
        acacia_ui_element_image_get(FfiEntity::from(canvas), FfiEntity::from(element), Out::from(&mut image)),
        StatusCode::Ok
    );
    image
}

fn shown(world: &World, canvas: acacia_core::Entity, element: acacia_core::Entity) -> Option<UIImage> {
    world
        .get_resource::<acacia_ui_mount::UIElementImages>()
        .and_then(|images| images.image(canvas, element))
}

fn texture_image(parts: TextureRefParts) -> UIImage {
    UIImage::from(texture_ref_from_parts(parts))
}

#[test]
fn element_image_set_shows_a_render_texture_until_the_empty_image_clears_it() {
    let (mut world, texture) = texture_world();
    enter_world(&mut world, |scope| {
        let (canvas, element) = scope.with_mut(mount_test_document);
        let render = texture_bytes(TextureRefParts::RuntimeRenderTexture(texture));
        assert_eq!(set(canvas, element, render), StatusCode::Ok);
        scope.with_mut(|world| {
            assert_eq!(
                shown(world, canvas, element),
                Some(texture_image(TextureRefParts::RuntimeRenderTexture(texture)))
            );
        });
        assert_eq!(get(canvas, element), render);

        assert_eq!(
            set(canvas, element, texture_bytes(TextureRefParts::Nil)),
            StatusCode::Ok
        );
        scope.with_mut(|world| assert_eq!(shown(world, canvas, element), None));
        assert_eq!(get(canvas, element), texture_bytes(TextureRefParts::Nil));
    })
    .expect("no world is bound");
}

#[test]
fn an_element_without_its_canvas_shows_and_reads_its_image() {
    let (mut world, texture) = texture_world();
    enter_world(&mut world, |scope| {
        let (canvas, element) = scope.with_mut(mount_test_document);
        let render = texture_bytes(TextureRefParts::RuntimeRenderTexture(texture));
        let element_bits = FfiEntity::from(element);
        assert_eq!(
            acacia_ui_element_image_set(FfiEntity(0), element_bits, Some(&render)),
            StatusCode::Ok
        );
        assert_eq!(get(canvas, element), render);
        let mut image = texture_bytes(TextureRefParts::Nil);
        assert_eq!(
            acacia_ui_element_image_get(FfiEntity(0), element_bits, Out::from(&mut image)),
            StatusCode::Ok
        );
        assert_eq!(image, render);

        let plain = FfiEntity::from(scope.with_mut(|world| world.spawn()));
        assert_eq!(
            acacia_ui_element_image_set(FfiEntity(0), plain, Some(&render)),
            StatusCode::EntityDead,
            "no canvas holds it"
        );
    })
    .expect("no world is bound");
}

#[test]
fn element_image_set_refuses_what_it_cannot_show() {
    use acacia_scripting_core::error_buffer::peek_last_error;

    let (mut world, texture) = texture_world();
    enter_world(&mut world, |scope| {
        let (canvas, element) = scope.with_mut(mount_test_document);
        let render = texture_bytes(TextureRefParts::RuntimeRenderTexture(texture));
        let stale = acacia_core::Entity::new(element.index(), element.generation() + 1);
        let plain = scope.with_mut(|world| world.spawn());
        assert_eq!(
            set(canvas, stale, render),
            StatusCode::InvalidArgument,
            "an element of an earlier mount"
        );
        let message = peek_last_error();
        assert!(message.contains("the handle names no live element"), "{message}");
        assert_eq!(
            set(plain, element, render),
            StatusCode::ComponentNotFound,
            "only an element of a canvas shows an image"
        );
        scope.with_mut(|world| assert_eq!(shown(world, canvas, element), None));
    })
    .expect("no world is bound");
}

#[test]
fn element_image_without_a_world_is_an_internal_error() {
    let entity = acacia_core::Entity::new(1, 1);
    assert_eq!(
        set(entity, entity, texture_bytes(TextureRefParts::Nil)),
        StatusCode::InternalError
    );
    let mut image = texture_bytes(TextureRefParts::Nil);
    assert_eq!(
        acacia_ui_element_image_get(FfiEntity::from(entity), FfiEntity::from(entity), Out::from(&mut image)),
        StatusCode::InternalError
    );
}

/// A 4x2 render texture in a format no element can draw.
fn half_float_texture(world: &mut World) -> u64 {
    world
        .resource_mut::<acacia_gpu::RuntimeRenderTextureRegistry>()
        .create(4, 2, acacia_gpu::TextureFormat::Rgba16Float)
        .expect("a render texture with area is created")
        .value()
}

/// Counts the warnings about images that elements cannot draw.
#[derive(Clone, Default)]
struct Reports(Arc<AtomicUsize>);

impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Reports {
    fn on_event(&self, event: &tracing::Event<'_>, _: Context<'_, S>) {
        let metadata = event.metadata();
        if metadata.target() == "acacia_ui_mount::element_image" && *metadata.level() == tracing::Level::WARN {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }
}

#[test]
fn an_image_a_script_sets_every_frame_is_reported_once() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut world, drawable) = texture_world();
    let undrawable = [half_float_texture(&mut world), half_float_texture(&mut world)];
    world.insert_resource(acacia_gpu::TextureStore::new());
    world.insert_resource(gpu);
    enter_world(&mut world, |scope| {
        let (canvas, element) = scope.with_mut(mount_test_document);
        let mut reports_of = |texture: u64| {
            let reports = Reports::default();
            let subscriber = tracing_subscriber::registry().with(reports.clone());
            acacia_tracing_test_support::with_subscriber(subscriber, || {
                for _ in 0..3 {
                    let image = texture_bytes(TextureRefParts::RuntimeRenderTexture(texture));
                    assert_eq!(set(canvas, element, image), StatusCode::Ok);
                    scope.with_mut(ui_element_image_system);
                }
            });
            reports.0.load(Ordering::Relaxed)
        };
        assert_eq!(reports_of(undrawable[0]), 1);
        assert_eq!(reports_of(undrawable[1]), 1, "another image has a report of its own");
        assert_eq!(reports_of(drawable), 0);
    })
    .expect("no world is bound");
}

#[test]
fn an_element_offers_paint_only_an_image_it_can_draw() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut world, drawable) = texture_world();
    let undrawable = half_float_texture(&mut world);
    world.insert_resource(acacia_gpu::TextureStore::new());
    world.insert_resource(gpu);
    enter_world(&mut world, |scope| {
        let (canvas, element) = scope.with_mut(mount_test_document);
        let source = UIDynamicSourceId::new(acacia_window::PRIMARY_WINDOW_ID, element);
        let mut offers = |parts: TextureRefParts| {
            assert_eq!(set(canvas, element, texture_bytes(parts)), StatusCode::Ok);
            scope.with_mut(|world| {
                ui_element_image_system(world);
                world.resource::<UIDynamicImageSources>().contains(source)
            })
        };
        let unloaded = TextureRefParts::RenderTexture(acacia_core::AssetId::new());
        for parts in [TextureRefParts::RuntimeRenderTexture(undrawable), unloaded] {
            assert!(offers(TextureRefParts::RuntimeRenderTexture(drawable)));
            assert!(!offers(parts), "{parts:?} leaves nothing of the image before it");
        }
        assert!(offers(TextureRefParts::RuntimeRenderTexture(drawable)));
    })
    .expect("no world is bound");
}

/// [`setup`] with an empty runtime texture registry.
fn runtime_texture_world() -> World {
    let mut world = setup();
    world.insert_resource(acacia_gpu::RuntimeTextureRegistry::new());
    world
}

/// A 4x2 runtime texture no GPU holds yet.
fn runtime_texture(world: &mut World) -> u64 {
    world
        .resource_mut::<acacia_gpu::RuntimeTextureRegistry>()
        .create(
            4,
            2,
            acacia_gpu::TextureFormat::Rgba8UnormSrgb,
            &acacia_rhi::GraphicsLimits::default(),
        )
        .expect("a texture with area is created")
        .value()
}

#[test]
fn element_image_set_shows_a_runtime_texture_until_the_empty_image_clears_it() {
    let mut world = runtime_texture_world();
    let texture = runtime_texture(&mut world);
    enter_world(&mut world, |scope| {
        let (canvas, element) = scope.with_mut(mount_test_document);
        let runtime = texture_bytes(TextureRefParts::RuntimeTexture(texture));
        assert_eq!(set(canvas, element, runtime), StatusCode::Ok);
        scope.with_mut(|world| {
            assert_eq!(
                shown(world, canvas, element),
                Some(texture_image(TextureRefParts::RuntimeTexture(texture)))
            );
        });
        assert_eq!(get(canvas, element), runtime);

        assert_eq!(
            set(canvas, element, texture_bytes(TextureRefParts::Nil)),
            StatusCode::Ok
        );
        scope.with_mut(|world| assert_eq!(shown(world, canvas, element), None));
    })
    .expect("no world is bound");
}

#[test]
fn element_image_set_draws_a_texture_asset_by_its_id() {
    let mut world = setup();
    let id = acacia_core::AssetId::new();
    enter_world(&mut world, |scope| {
        let (canvas, element) = scope.with_mut(mount_test_document);
        let asset = texture_bytes(TextureRefParts::Texture(id));
        assert_eq!(set(canvas, element, asset), StatusCode::Ok);
        scope.with_mut(|world| {
            assert_eq!(
                shown(world, canvas, element),
                Some(texture_image(TextureRefParts::Texture(id)))
            );
            assert!(
                world
                    .get_resource::<acacia_ui_paint::UIDynamicImageSources>()
                    .is_some_and(|s| s.is_empty())
            );
        });
        assert_eq!(get(canvas, element), asset);
    })
    .expect("no world is bound");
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
    let mut bytes = acacia_image::ATEX_MAGIC.to_vec();
    for word in [
        acacia_image::ATEX_VERSION,
        1,
        1,
        acacia_image::ImageFormat::Rgba8.stable_id(),
        1,
        4,
    ] {
        bytes.extend_from_slice(&word.to_le_bytes());
    }
    bytes.extend_from_slice(&[255, 0, 0, 255]);
    enter_world(&mut world, |scope| {
        let (canvas, element) = scope.with_mut(mount_test_document);
        let (status, texture) = acacia_ffi_abi::out_value(|out| {
            // SAFETY: `bytes` is `bytes.len()` readable bytes.
            unsafe {
                acacia_rendering_ffi::texture::acacia_runtime_texture_create_from_image(
                    bytes.as_ptr(),
                    bytes.len() as i32,
                    1,
                    out,
                )
            }
        });
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            set(canvas, element, texture_bytes(TextureRefParts::RuntimeTexture(texture))),
            StatusCode::Ok
        );
        scope.with_mut(|world| {
            assert_eq!(
                shown(world, canvas, element),
                Some(texture_image(TextureRefParts::RuntimeTexture(texture)))
            );
        });
    })
    .expect("no world is bound");
}
