use super::*;
use crate::ffi_types::FfiUIImage;
use acacia_core::engine::EntityBits;
use acacia_core::engine::{TextureRefParts, asset_id_as_bytes, asset_id_from_bytes, texture_ref_from_parts};
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::WorldScope;
use acacia_scripting_core::types::FfiTextureRef;
use acacia_ui_mount::{UIImageParts, ui_image_from_parts};

const SPRITE: acacia_core::AssetId = asset_id_from_bytes([7; 16]);

fn texture(parts: TextureRefParts) -> FfiTextureRef {
    texture_ref_from_parts(parts).into()
}

fn sprite_image() -> FfiUIImage {
    FfiUIImage {
        sprite: *asset_id_as_bytes(&SPRITE),
        texture: texture(TextureRefParts::Nil),
    }
}

/// A canvas with no document mounted, and an element that is not in it.
fn canvas_without_a_document(scope: &mut WorldScope) -> (FfiEntity, FfiEntity) {
    let canvas = FfiEntity::from(scope.with_mut(|world| world.spawn()));
    assert_eq!(
        acacia_ui_canvas_add(canvas, Some(&default_ffi_canvas())),
        StatusCode::Ok
    );
    (canvas, FfiEntity::from(acacia_core::Entity::new(1, 1)))
}

#[test]
fn the_empty_image_clears_an_element_and_one_for_no_element_is_refused() {
    let mut world = setup();
    enter_world(&mut world, |scope| {
        let (canvas, element) = canvas_without_a_document(scope);
        let empty = FfiUIImage {
            sprite: [0; 16],
            texture: texture(TextureRefParts::Nil),
        };
        assert_eq!(
            acacia_ui_element_image_set(canvas, element, Some(&empty)),
            StatusCode::Ok
        );

        let runtime = FfiUIImage {
            sprite: [0; 16],
            texture: texture(TextureRefParts::RuntimeTexture(7)),
        };
        assert_eq!(
            acacia_ui_element_image_set(canvas, element, Some(&runtime)),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "the handle names no live element: ForeignInstance");
    })
    .expect("no world is bound");
}

#[test]
fn bytes_a_script_never_makes_are_refused_before_the_element_is_looked_at() {
    let mut world = setup();
    enter_world(&mut world, |scope| {
        let (canvas, element) = canvas_without_a_document(scope);
        let both = FfiUIImage {
            texture: texture(TextureRefParts::RuntimeRenderTexture(3)),
            ..sprite_image()
        };
        assert_eq!(
            acacia_ui_element_image_set(canvas, element, Some(&both)),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "image: an image is a sprite or a texture, not both");

        let mut no_handle = texture(TextureRefParts::RuntimeTexture(7));
        no_handle.handle = 0;
        let no_handle = FfiUIImage {
            sprite: [0; 16],
            texture: no_handle,
        };
        assert_eq!(
            acacia_ui_element_image_set(canvas, element, Some(&no_handle)),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            peek_last_error(),
            "image: a runtime or render texture needs a non-zero handle"
        );

        assert_eq!(
            acacia_ui_element_image_set(canvas, element, None),
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
}

#[test]
fn a_sprite_is_decoded_only_where_the_2d_rendering_package_is_built() {
    let mut world = setup();
    enter_world(&mut world, |scope| {
        let (canvas, element) = canvas_without_a_document(scope);
        let status = acacia_ui_element_image_set(canvas, element, Some(&sprite_image()));
        if ui_image_from_parts(UIImageParts::Sprite(SPRITE)).is_some() {
            assert_eq!(status, StatusCode::InvalidArgument);
            assert_eq!(peek_last_error(), "the handle names no live element: ForeignInstance");
        } else {
            assert_eq!(status, StatusCode::Unsupported);
            assert_eq!(peek_last_error(), "image: a sprite needs the 2D rendering package");
        }
    })
    .expect("no world is bound");
}

#[test]
fn an_element_that_was_handed_nothing_reads_the_empty_image() {
    let mut world = setup();
    enter_world(&mut world, |scope| {
        let (canvas, element) = canvas_without_a_document(scope);
        let mut image = sprite_image();
        assert_eq!(
            acacia_ui_element_image_get(canvas, element, Out::from(&mut image)),
            StatusCode::Ok
        );
        assert_eq!(
            image,
            FfiUIImage {
                sprite: [0; 16],
                texture: texture(TextureRefParts::Nil),
            }
        );

        let plain = FfiEntity::from(scope.with_mut(|world| world.spawn()));
        assert_eq!(
            acacia_ui_element_image_get(plain, element, Out::from(&mut image)),
            StatusCode::ComponentNotFound
        );
        assert_eq!(
            acacia_ui_element_image_get(canvas, element, Out::null()),
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
}
