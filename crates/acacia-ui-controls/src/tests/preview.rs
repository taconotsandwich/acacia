use super::*;
fn context(identity: &str) -> Context<'_> {
    Context {
        identity,
        viewport: [200.0, 100.0],
        image: [100.0, 100.0],
        selectable: true,
    }
}
#[test]
fn contained_image_pick_ignores_bars_and_consumes_the_press() {
    let mut preview = Preview::default();
    let context = context("image");
    preview.transition(Event::Press([10.0, 50.0]), &context);
    assert_eq!(preview.transition(Event::Release([10.0, 50.0]), &context), None);
    preview.transition(Event::Press([75.0, 50.0]), &context);
    assert_eq!(
        preview.transition(Event::Release([75.0, 50.0]), &context),
        Some([0.25, 0.5])
    );
    assert_eq!(preview.transition(Event::Release([75.0, 50.0]), &context), None);
}
#[test]
fn pan_and_zoom_clamp_without_turning_a_drag_into_a_selection() {
    let mut preview = Preview::default();
    let context = context("image");
    preview.transition(Event::Zoom(2.0), &context);
    preview.transition(Event::Press([0.0, 0.0]), &context);
    preview.transition(Event::Move([500.0, 500.0]), &context);
    assert_eq!(preview.pan, [100.0, 50.0]);
    assert_eq!(preview.transition(Event::Release([100.0, 50.0]), &context), None);
    preview.transition(Event::Zoom(0.1), &context);
    assert_eq!(preview.scale, 1.0);
    assert_eq!(preview.pan, [0.0; 2]);
    preview.transition(Event::Zoom(100.0), &context);
    assert_eq!(preview.scale, 8.0);
}
#[test]
fn replacing_content_or_cancelling_cannot_pick_a_new_target() {
    let mut preview = Preview::default();
    preview.transition(Event::Press([100.0, 50.0]), &context("old"));
    assert_eq!(preview.transition(Event::Release([100.0, 50.0]), &context("new")), None);
    preview.transition(Event::Press([100.0, 50.0]), &context("new"));
    preview.transition(Event::Cancel, &context("new"));
    assert_eq!(preview.transition(Event::Release([100.0, 50.0]), &context("new")), None);
    preview.transition(Event::Zoom(2.0), &context("new"));
    preview.transition(Event::Sync, &context("new"));
    assert_eq!(preview.scale, 2.0);
}
fn click(preview: &mut Preview, position: [f32; 2], context: &Context<'_>) -> Option<[f32; 2]> {
    preview.transition(Event::Press(position), context);
    preview.transition(Event::Release(position), context)
}
/// A drag pans by how far the pointer moved, not by where it is.
#[test]
fn a_drag_pans_by_the_distance_the_pointer_moved() {
    let mut preview = Preview::default();
    let context = context("image");
    preview.transition(Event::Zoom(2.0), &context);
    preview.transition(Event::Press([10.0, 10.0]), &context);
    preview.transition(Event::Move([30.0, 20.0]), &context);
    assert_eq!(preview.pan, [20.0, 10.0]);
    preview.transition(Event::Move([25.0, 30.0]), &context);
    assert_eq!(preview.pan, [15.0, 20.0]);
}
/// An image smaller than its viewport is scaled up until it fits, and a
/// pick reads where it lands in the image as drawn.
#[test]
fn a_small_image_is_picked_where_it_is_drawn_scaled_up() {
    let mut preview = Preview::default();
    let context = Context {
        image: [50.0, 50.0],
        ..context("image")
    };
    // Twice its size, 100 across, centred in the 200 wide viewport.
    assert_eq!(click(&mut preview, [75.0, 50.0], &context), Some([0.25, 0.5]));
    assert_eq!(click(&mut preview, [150.0, 100.0], &context), Some([1.0, 1.0]));
    assert_eq!(click(&mut preview, [40.0, 50.0], &context), None);
}
/// An image or a viewport with no positive size has nothing drawn to pick,
/// wherever the click lands.
#[test]
fn an_image_or_viewport_without_a_positive_size_picks_nothing() {
    let sized = |viewport: [f32; 2], image: [f32; 2]| Context {
        viewport,
        image,
        ..context("image")
    };
    for context in [
        sized([200.0, 100.0], [0.0, 100.0]),
        sized([200.0, 100.0], [-100.0, 100.0]),
        sized([0.0, 100.0], [100.0, 100.0]),
        sized([-200.0, 100.0], [100.0, 100.0]),
    ] {
        let mut preview = Preview::default();
        for x in [-50.0, 0.0, 50.0, 100.0, 150.0, 200.0] {
            for y in [0.0, 25.0, 50.0, 75.0, 100.0] {
                assert_eq!(
                    click(&mut preview, [x, y], &context),
                    None,
                    "viewport {:?}, image {:?}, at ({x}, {y})",
                    context.viewport,
                    context.image
                );
            }
        }
    }
}
