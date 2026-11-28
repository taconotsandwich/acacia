use super::*;

#[test]
fn a_screen_rect_marks_the_requested_edges() {
    let width = 8;
    let height = 8;
    let mut frame = vec![0_u8; width * height * 4];
    for pixel in frame.as_chunks_mut::<4>().0 {
        pixel[3] = 255;
    }

    let mut marks = OverlayMarks::new(width as u32, height as u32);
    marks.screen_rect([1, 2, 4, 3], [255, 0, 0, 255]);
    marks.paint(&mut frame, None);

    let top_left = (2 * width + 1) * 4;
    let bottom_right = (5 * width + 5) * 4;
    assert_eq!(frame[top_left], 255);
    assert_eq!(frame[bottom_right], 255);
}

/// Pixels the authoring guides paint over the black base frame for one
/// light at the origin.
pub fn light_guide_pixels(
    add_light: impl FnOnce(&mut ViewportRenderer, acacia_core::Entity),
) -> usize {
    let mut r = ViewportRenderer::new(64, 64);
    let entity = r.app.world.spawn();
    r.app.world.add_component(entity, at(Vec3::ZERO));
    add_light(&mut r, entity);
    r.presentable_frame()
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| px[0] != 0 || px[1] != 0 || px[2] != 0)
        .count()
}
