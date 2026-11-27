//! The project list and the panes around it.

use super::*;

/// The list takes every column the inspector leaves it, and the inspector
/// keeps its width however wide the window is.
#[test]
fn the_list_takes_the_free_width_beside_a_fixed_inspector() {
    let fixture = Fixture::new();
    let store = fixture.app.world.resource::<UiDocumentStore>();
    let document = store.get(fixture.canvas).unwrap();
    let rect =
        |id| acacia_ui_mount::presentation_element_rect(&fixture.app.world, document, fixture.element(id)).unwrap();
    let (list, details) = (rect("project-list"), rect("details"));
    assert_eq!(details.width.get(), 330.0);
    assert_eq!(list.width.get(), 1120.0 - 330.0);
    assert_eq!(list.x + list.width.get(), details.x);
    assert_eq!(list.height.get(), details.height.get());
}
