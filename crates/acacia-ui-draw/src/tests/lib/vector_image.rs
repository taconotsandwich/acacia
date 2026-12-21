use super::*;
use crate::test_support::vector_image::RED;
use crate::test_support::vector_image::*;

const LIME: [f32; 4] = [0.0, 1.0, 0.0, 1.0];

#[test]
pub(crate) fn an_img_naming_a_vector_image_fills_its_drawing_over_its_box() {
    crate::test_support::vector_image::an_img_naming_a_vector_image_fills_its_drawing_over_its_box();
}

#[test]
pub(crate) fn cover_cuts_the_drawing_off_at_its_box() {
    crate::test_support::vector_image::cover_cuts_the_drawing_off_at_its_box();
}

#[test]
fn contain_keeps_the_whole_drawing_inside_its_box() {
    let world = painted("contain", "assets/icon.svg", &square(RED));
    assert_eq!(solid_bounds(&world, RED), [10.0, 0.0, 30.0, 20.0]);
}

#[test]
fn a_drawing_imported_again_is_painted_again() {
    let (mut world, _) = input_canvas(&document("fill", "assets/icon.svg"), 100, 100);
    let (server, handle) = served(&square(RED));
    world.insert_resource(server);
    ui_paint_system(&mut world);
    assert_eq!(solid_bounds(&world, RED), [0.0, 0.0, 40.0, 20.0]);

    assert!(acacia_loader::engine::handle_reload_with(&handle, square(LIME)));
    ui_paint_system(&mut world);
    let list = world.resource::<UIDrawList>();
    assert!(!list.path_vertices.is_empty());
    assert!(list.path_vertices.iter().all(|vertex| vertex.color == LIME));
}

#[test]
fn an_img_naming_any_other_asset_is_still_sampled() {
    let world = painted("fill", "assets/photo.png", &square(RED));
    let list = world.resource::<UIDrawList>();
    assert!(list.path_vertices.is_empty());
    assert_eq!(list.image_instances.len(), 1);
}
