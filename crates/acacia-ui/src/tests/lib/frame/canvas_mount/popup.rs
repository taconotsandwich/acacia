// The popups of a mounted canvas are the window's, the way a popup a
// component opens is in Slint wherever the component is embedded: placed
// against the window rather than the mount box, drawn over everything the host
// draws from no clip, and pressed wherever they are.

use super::input::{input_world, press, settle};
use super::paint::{COVER, entry_batches, fills};
use super::*;

/// An opener near the bottom of the mounted canvas, and a list that opens
/// below it, taller than the room the mount box has left there.
const OPENER_DOC: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#opener { position: absolute; left: 0; top: 250px; width: 100px; height: 20px; }
#list { width: 100px; height: 120px; background-color: #00ff00; }
</style></head><body><div id="opener"></div><div id="list"></div></body></html>"#;

/// The fill of `#list`, in the linear form paint hands the GPU.
const LIST: [f32; 4] = [0.0, 1.0, 0.0, 1.0];

/// Mount a canvas of [`OPENER_DOC`] at `#panel` of `host`, open its list
/// below the opener, and answer the canvas and the list.
fn open_list(world: &mut World, host: acacia_core::Entity) -> (acacia_core::Entity, u32) {
    let panel = element(world, host, "panel");
    let child = world.spawn();
    world.add_component(child, overlay(loaded(OPENER_DOC), OTHER_WINDOW));
    world.add_component(
        child,
        UICanvasMount {
            host,
            element: panel,
        },
    );
    settle(world);
    let opener = node_index(world, child, "#opener");
    let list = node_index(world, child, "#list");
    world
        .resource_mut::<UiDocumentStore>()
        .get_mut(child)
        .expect("the child is mounted")
        .open_popup(
            list,
            UiPopupAnchor::Element(opener),
            BELOW,
            acacia_ui_mount::UiPopupBehavior::default(),
        );
    settle(world);
    (child, list)
}

#[test]
fn a_popup_of_a_mounted_canvas_is_placed_against_the_window() {
    let (mut world, host) = input_world();
    let (child, _) = open_list(&mut world, host);

    // The content box is 276 tall at (92, 72) and the opener ends 6 above its
    // bottom: the list has no room below it in the box, and room on the
    // window.
    assert_eq!(
        window_rect_of(&world, child, "#list"),
        Some([92.0, 342.0, 100.0, 120.0]),
        "the list opens below its opener, past the mount box"
    );
}

#[test]
fn a_popup_of_a_mounted_canvas_is_drawn_over_its_host_from_no_clip() {
    let (mut world, host) = input_world();
    open_list(&mut world, host);

    let list = fills(&world, LIST);
    assert_eq!(list.len(), 1, "the list is drawn once: {list:?}");
    let list = &list[0];
    assert!(entry_batches(&world, host).contains(&list.batch));
    assert_eq!(list.rect, [0.0, 270.0, 100.0, 120.0]);
    assert_eq!(
        list.transform,
        Some([1.0, 0.0, 0.0, 1.0, 92.0, 72.0]),
        "through the map the mounted document is drawn through"
    );
    assert_eq!(list.clip, None, "the mount box does not cut a popup");
    let cover = fills(&world, COVER);
    assert_eq!(cover.len(), 1);
    assert!(
        cover[0].batch < list.batch,
        "the popup is over what the host draws after the element"
    );
}

#[test]
fn a_popup_of_a_mounted_canvas_takes_a_press_outside_the_mount_box() {
    let (mut world, host) = input_world();
    let (child, list) = open_list(&mut world, host);

    // Below the panel, which ends at 360 on the window.
    assert_eq!(press(&mut world, [142.0, 400.0]), vec![(child, list)]);
}
