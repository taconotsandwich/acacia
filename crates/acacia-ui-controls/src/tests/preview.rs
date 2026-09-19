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
    assert_eq!(
        preview.transition(Event::Release([10.0, 50.0]), &context),
        None
    );
    preview.transition(Event::Press([75.0, 50.0]), &context);
    assert_eq!(
        preview.transition(Event::Release([75.0, 50.0]), &context),
        Some([0.25, 0.5])
    );
    assert_eq!(
        preview.transition(Event::Release([75.0, 50.0]), &context),
        None
    );
}
#[test]
fn pan_and_zoom_clamp_without_turning_a_drag_into_a_selection() {
    let mut preview = Preview::default();
    let context = context("image");
    preview.transition(Event::Zoom(2.0), &context);
    preview.transition(Event::Press([0.0, 0.0]), &context);
    preview.transition(Event::Move([500.0, 500.0]), &context);
    assert_eq!(preview.pan, [100.0, 50.0]);
    assert_eq!(
        preview.transition(Event::Release([100.0, 50.0]), &context),
        None
    );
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
    assert_eq!(
        preview.transition(Event::Release([100.0, 50.0]), &context("new")),
        None
    );
    preview.transition(Event::Press([100.0, 50.0]), &context("new"));
    preview.transition(Event::Cancel, &context("new"));
    assert_eq!(
        preview.transition(Event::Release([100.0, 50.0]), &context("new")),
        None
    );
    preview.transition(Event::Zoom(2.0), &context("new"));
    preview.transition(Event::Sync, &context("new"));
    assert_eq!(preview.scale, 2.0);
}
