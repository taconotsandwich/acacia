// Canvases mounted at one element, or at elements one inside another, are
// drawn one over another, and a pointer that reaches several of them is the
// topmost one's, the way the topmost of overlapping elements takes it.

use super::input::{ON_TARGET, input_world, mount_controls, press, settle};
use super::*;

/// A list a mounted canvas opens as a popup at a point of its own.
const LIST_DOC: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#list { width: 100px; height: 120px; }
</style></head><body><div id="list"></div></body></html>"#;

#[test]
fn of_two_canvases_mounted_at_one_element_the_one_drawn_over_takes_the_pointer() {
    let (mut world, host) = input_world();
    let panel = element(&world, host, "panel");
    // Mounted second, so drawn second, over the first.
    mount_controls(&mut world, host, panel);
    let over = mount_controls(&mut world, host, panel);
    let target = node_index(&world, over, "#target");

    assert_eq!(press(&mut world, ON_TARGET), vec![(over, target)]);
}

#[test]
fn a_canvas_mounted_at_an_element_is_over_one_mounted_inside_that_element() {
    let (mut world, host) = input_world();
    let panel = element(&world, host, "panel");
    let menu = element(&world, host, "menu");
    // The panel's canvas is drawn after what the panel holds, so over the
    // one mounted at its menu, though mounted first.
    let outer = mount_controls(&mut world, host, panel);
    mount_controls(&mut world, host, menu);
    let target = node_index(&world, outer, "#target");

    // On `#menu`, 100 by 50 at the corner of the panel's content box at
    // (92, 72), and clear of `#cover`.
    assert_eq!(press(&mut world, [180.0, 110.0]), vec![(outer, target)]);
}

#[test]
fn a_popup_of_a_canvas_drawn_under_another_is_over_that_one() {
    let (mut world, host) = input_world();
    let panel = element(&world, host, "panel");
    let under = world.spawn();
    world.add_component(under, overlay(loaded(LIST_DOC), OTHER_WINDOW));
    world.add_component(
        under,
        UICanvasMount {
            host,
            element: panel,
        },
    );
    settle(&mut world);
    mount_controls(&mut world, host, panel);
    let list = node_index(&world, under, "#list");
    world
        .resource_mut::<UiDocumentStore>()
        .get_mut(under)
        .expect("the canvas is mounted")
        .open_popup(
            list,
            UiPopupAnchor::Point([10.0, 10.0]),
            BELOW,
            acacia_ui_mount::UiPopupBehavior::default(),
        );
    settle(&mut world);

    // The list is at (102, 82) on the window and 100 by 120, inside the box
    // the canvas mounted over it fills.
    assert_eq!(press(&mut world, [180.0, 180.0]), vec![(under, list)]);
}
