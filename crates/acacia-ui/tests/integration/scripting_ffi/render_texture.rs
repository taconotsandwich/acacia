use super::*;
use acacia_scripting_ffi::ffi::ui::acacia_ui_element_render_texture_set;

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

fn show(canvas: acacia_core::Entity, element: acacia_ui::UiElementId, texture: u64) -> StatusCode {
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
    element: acacia_ui::UiElementId,
) -> Option<acacia_ui::UiElementImage> {
    world
        .get_resource::<acacia_ui::UiElementImages>()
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
                Some(acacia_ui::UiElementImage::RenderTexture(texture))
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
        let stale = acacia_ui::UiElementId::new(element.slot, element.generation + 1);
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
            acacia_ui::UiElementId::new(1, 1),
            0
        ),
        StatusCode::InternalError
    );
}
