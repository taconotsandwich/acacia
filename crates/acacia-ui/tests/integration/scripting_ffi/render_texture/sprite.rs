//! The element image exports with a sprite, which only a build with the 2D
//! rendering package shows. Nothing here needs a GPU.

use super::*;

#[test]
fn element_image_set_draws_a_sprite_by_its_id() {
    let mut world = setup();
    let id = acacia_core::AssetId::new();
    enter_world(&mut world, |scope| {
        let (canvas, element) = scope.with_mut(mount_test_document);
        let sprite = FfiUIImage {
            sprite: *acacia_core::engine::asset_id_as_bytes(&id),
            ..texture_bytes(TextureRefParts::Nil)
        };
        assert_eq!(set(canvas, element, sprite), StatusCode::Ok);
        scope.with_mut(|world| {
            assert_eq!(
                shown(world, canvas, element),
                acacia_ui_mount::ui_image_from_parts(acacia_ui_mount::UIImageParts::Sprite(id))
            );
        });
        assert_eq!(get(canvas, element), sprite);
    })
    .expect("no world is bound");
}
