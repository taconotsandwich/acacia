// A clip path cuts the box it is set on and everything inside it. Paint states
// the shape once, in the same tree a rectangular clip goes into, and hit
// testing reads that shape rather than whatever the renderer drew it with -- so
// the pointer stops exactly at the edge the screen shows.

/// One absolutely placed box, clipped to `clip_path`, painting a background so
/// it produces exactly one batch.
pub(in crate::systems) fn clip_path_canvas(clip_path: &str) -> (World, acacia_core::Entity) {
    clipped_canvas(&format!(
        concat!(
            "<style>#shape {{ left: 0; top: 0; width: 100px; height: 100px;",
            " clip-path: {}; background-color: #ff0000; }}</style>",
            "<div id=\"shape\"></div>"
        ),
        clip_path
    ))
}

/// A shaped clip is a node like any other: the box states it, the batch names
/// it, and the scissor falls back to the rectangle the shape fits inside.
#[test]
fn a_clip_path_states_its_shape_in_the_tree() {
    let (world, _) = clip_path_canvas("circle(50px at 50px 50px)");
    let draw_list = world.resource::<UiDrawList>();
    let batch = &draw_list.batches[0];

    assert_eq!(
        draw_list.clips.shape(batch.clip),
        &acacia_ui_paint::ClipShape::Ellipse {
            center: [50.0, 50.0],
            radii: [50.0, 50.0],
        },
        "a circle is an ellipse whose radii agree"
    );
    assert!(
        !draw_list.clips.is_rectangular(batch.clip),
        "a circle is not a scissor, so the batch needs coverage as well"
    );
    assert_eq!(
        draw_list.scissor(batch),
        Some([0, 0, 100, 100]),
        "the scissor is the box the shape fits inside, never tighter"
    );
}

/// An inset with square corners is a rectangle however it was written, so it
/// keeps the hardware scissor rather than asking for a mask it does not need.
#[test]
fn an_inset_with_square_corners_stays_a_scissor() {
    let (world, _) = clip_path_canvas("inset(10px)");
    let draw_list = world.resource::<UiDrawList>();
    let batch = &draw_list.batches[0];

    assert_eq!(
        draw_list.clips.shape(batch.clip),
        &acacia_ui_paint::ClipShape::Rect([10.0, 10.0, 80.0, 80.0])
    );
    assert!(draw_list.clips.is_rectangular(batch.clip));
    assert_eq!(draw_list.scissor(batch), Some([10, 10, 80, 80]));
}

/// Rounding the corners of the same inset keeps the rectangle and cuts its
/// corners, which the scissor alone cannot state.
#[test]
fn rounding_an_inset_asks_for_more_than_a_scissor() {
    let (world, _) = clip_path_canvas("inset(10px round 20px)");
    let draw_list = world.resource::<UiDrawList>();
    let batch = &draw_list.batches[0];

    assert_eq!(
        draw_list.clips.shape(batch.clip),
        &acacia_ui_paint::ClipShape::RoundedRect {
            rect: [10.0, 10.0, 80.0, 80.0],
            radii: [[20.0; 2]; 4],
        }
    );
    assert!(!draw_list.clips.is_rectangular(batch.clip));
    assert_eq!(
        draw_list.scissor(batch),
        Some([10, 10, 80, 80]),
        "the corners are cut inside the scissor, not by it"
    );
}
