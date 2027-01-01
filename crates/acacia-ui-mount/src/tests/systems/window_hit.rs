//! What a point on a window reaches: a canvas mounted at an element only where
//! its host shows that element, its own popups anywhere, the canvas drawn
//! highest of those mounted at one place, and nothing past a modal popup. A
//! press lands on the first canvas that reaches something there.

use super::*;
use crate::canvas::UICanvasMount;
use crate::popup::{UIPopupAnchor, UIPopupBehavior};
use crate::systems::canvas_sync::mark_canvas_layout_dirty;
use crate::systems::mount::{CanvasMount, MountLayers, routing_order};
use crate::systems::ui_popup_placement_system;
use crate::systems::window_hit::{
    UICanvasTarget, UIModalReach, UIPointerSample, UIWindowHit, UIWindowPointing, canvas_target_at, hit_test_window,
};
use crate::test_support::systems::{BELOW, mount_routed_canvas, settle_documents, two_window_input_world};
use acacia_ui_api::UIPointerId;

/// A 200 by 100 window's host: a panel to mount a page at, holding a menu it
/// can open as a popup; a box drawn over the panel's corner; and a scroller
/// whose second row is as wide as the scroller, under its bar.
const HOST: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#panel { position: absolute; left: 10px; top: 10px; width: 100px; height: 60px; }
#menu { width: 40px; height: 20px; }
#cover { position: absolute; left: 10px; top: 10px; width: 20px; height: 20px; }
#scroller { position: absolute; left: 130px; top: 0; width: 60px; height: 60px; overflow: auto; }
#spacer { width: 60px; height: 40px; }
#inner { width: 60px; height: 60px; }
</style></head><body><div id="panel"><div id="menu"></div></div><div id="cover"></div>
<div id="scroller"><div id="spacer"></div><div id="inner"></div></div></body></html>"#;

/// A page that fills whatever it is mounted at, with a tip it can open.
const PAGE: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#tip { width: 30px; height: 10px; }
#target { position: absolute; left: 0; top: 0; width: 100%; height: 100%; }
</style></head><body><div id="tip"></div><div id="target"></div></body></html>"#;

/// A canvas over the whole window that takes no pointer but on the lid it can
/// open as a modal popup.
const FRONT: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; pointer-events: none; }
#lid { width: 20px; height: 20px; pointer-events: auto; }
</style></head><body><div id="lid"></div></body></html>"#;

/// Inside the panel, clear of the box over its corner and of the menu.
const ON_PAGE: [f32; 2] = [60.0, 50.0];
/// Inside the panel, where the menu opens below the box over its corner.
const ON_MENU: [f32; 2] = [40.0, 40.0];
/// On the box the host draws over the panel's corner.
const ON_COVER: [f32; 2] = [20.0, 20.0];
/// On the scroller's bar, over the right edge of its second row.
const ON_BAR: [f32; 2] = [188.0, 50.0];
/// Below the panel, where the page's tip opens below the page.
const ON_TIP: [f32; 2] = [20.0, 75.0];

/// The [`HOST`] canvas on the primary window of a world routing reads.
fn host_world() -> (World, acacia_core::Entity) {
    let (world, host, _) = two_window_input_world(HOST, "<!DOCTYPE html><html><body></body></html>");
    (world, host)
}

/// Mount a canvas of `markup` at the element `id` of `host`, and lay it out.
fn mount(world: &mut World, host: acacia_core::Entity, id: &str, markup: &str) -> acacia_core::Entity {
    let element = canvas(world, host)
        .element_handle(world, id)
        .expect("the host authors the element");
    let page = mount_routed_canvas(world, markup, PRIMARY_WINDOW_ID, 0);
    crate::test_support::systems::with_canvas_mut(world, page, |world, state| {
        state.mount = Some(CanvasMount::new(UICanvasMount { host, element }));
        mark_canvas_layout_dirty(world, state);
    });
    settle_documents(world);
    page
}

/// Open `selector` of `canvas` as a popup below `anchor`, and place it.
fn open(world: &mut World, canvas: acacia_core::Entity, selector: &str, anchor: UIPopupAnchor, modal: bool) {
    let node = node_index(world, canvas, selector);
    let behavior = UIPopupBehavior {
        modal,
        ..UIPopupBehavior::default()
    };
    let opened = crate::test_support::systems::with_canvas_mut(world, canvas, |world, state| {
        state.open_popup(world, node, anchor, BELOW, behavior)
    });
    assert!(opened);
    settle_documents(world);
    ui_popup_placement_system(world);
}

/// The primary window's canvases in the order a pointer meets them.
fn canvases(world: &World) -> Vec<acacia_core::Entity> {
    routing_order(world)
        .into_iter()
        .find_map(|(window, canvases)| (window == PRIMARY_WINDOW_ID).then_some(canvases))
        .expect("the primary window holds canvases")
}

/// Where one pointer at `at` on the primary window is on each canvas, its
/// press bound to `held`.
fn pointing(world: &World, at: [f32; 2], held: Option<acacia_core::Entity>) -> UIWindowPointing {
    let pointer = UIPointerSample {
        pointer: UIPointerId::new(1),
        position: at,
        ray: None,
        away: false,
    };
    let frame_context = crate::systems::ui_frame_context(world);
    let store = world.resource::<UIDocumentStore>();
    UIWindowPointing::read(world, &frame_context, &store, &canvases(world), &[pointer], |_| held)
}

/// What a pointer at `at` lands on on each canvas that sees it, front first.
fn targets(world: &World, at: [f32; 2]) -> Vec<(acacia_core::Entity, UICanvasTarget)> {
    let pointing = pointing(world, at, None);
    let order = canvases(world);
    let store = world.resource::<UIDocumentStore>();
    let modal = UIModalReach::read(world, &store, &order);
    order
        .iter()
        .filter_map(|&canvas| {
            let position = pointing.position(canvas, 0)?;
            Some((
                canvas,
                canvas_target_at(world, store.get(canvas)?, canvas, position, &modal)?,
            ))
        })
        .collect()
}

#[test]
fn a_point_inside_the_element_a_page_is_mounted_at_is_the_pages_and_not_the_hosts() {
    let (mut world, host) = host_world();
    let page = mount(&mut world, host, "panel", PAGE);
    let target = node_index(&world, page, "#target");

    let pointing = pointing(&world, ON_PAGE, None);
    assert_eq!(
        pointing.position(page, 0),
        Some([50.0, 40.0]),
        "in the page's own space"
    );
    assert_eq!(
        pointing.position(host, 0),
        None,
        "what the page takes, the host does not see"
    );
    let panel = node_index(&world, host, "#panel");
    assert_eq!(
        pointing.hovered_host(host, 0),
        Some(panel),
        "the host learns its panel holds it"
    );
    assert_eq!(targets(&world, ON_PAGE), vec![(page, UICanvasTarget::Element(target))]);
}

#[test]
fn a_box_the_host_draws_over_the_mount_takes_the_point() {
    let (mut world, host) = host_world();
    let page = mount(&mut world, host, "panel", PAGE);
    let cover = node_index(&world, host, "#cover");

    assert_eq!(pointing(&world, ON_COVER, None).position(page, 0), None);
    assert_eq!(targets(&world, ON_COVER), vec![(host, UICanvasTarget::Element(cover))]);
}

#[test]
fn a_popup_the_host_opens_over_the_mount_takes_the_point() {
    let (mut world, host) = host_world();
    let page = mount(&mut world, host, "panel", PAGE);
    let target = node_index(&world, page, "#target");
    let cover = node_index(&world, host, "#cover");
    let menu = node_index(&world, host, "#menu");
    assert_eq!(targets(&world, ON_MENU), vec![(page, UICanvasTarget::Element(target))]);

    open(&mut world, host, "#menu", UIPopupAnchor::Element(cover), false);

    assert_eq!(
        targets(&world, ON_MENU),
        vec![(host, UICanvasTarget::Element(menu))],
        "the menu is written inside the panel, and still drawn over the page mounted there"
    );
}

#[test]
fn a_scrollbar_the_host_draws_over_the_mount_takes_the_point() {
    let (mut world, host) = host_world();
    let page = mount(&mut world, host, "inner", PAGE);
    let scroller = node_index(&world, host, "#scroller");

    assert_eq!(pointing(&world, ON_BAR, None).position(page, 0), None);
    let landed = targets(&world, ON_BAR);
    assert!(
        matches!(landed.as_slice(), [(canvas, UICanvasTarget::Scrollbar(bar))]
            if *canvas == host && bar.node == scroller),
        "the scroller's bar stands over its row and the page mounted there: {landed:?}"
    );
}

#[test]
fn a_popup_the_page_opens_past_its_element_takes_the_point_there() {
    let (mut world, host) = host_world();
    let page = mount(&mut world, host, "panel", PAGE);
    let target = node_index(&world, page, "#target");
    let tip = node_index(&world, page, "#tip");
    assert_eq!(
        pointing(&world, ON_TIP, None).position(page, 0),
        None,
        "below the panel is the host's"
    );

    open(&mut world, page, "#tip", UIPopupAnchor::Element(target), false);

    assert_eq!(
        targets(&world, ON_TIP),
        vec![(page, UICanvasTarget::Element(tip))],
        "a mounted canvas's popups are drawn over the whole window"
    );
}

#[test]
fn of_two_pages_mounted_at_one_element_the_one_drawn_higher_takes_the_point() {
    let (mut world, host) = host_world();
    let over = mount(&mut world, host, "panel", PAGE);
    let under = mount(&mut world, host, "panel", PAGE);
    for (page, document) in [(over, 5), (under, 1)] {
        let mut store = world.resource_mut::<UIDocumentStore>();
        let mount = store
            .get_mut(page)
            .and_then(|state| state.mount.as_mut())
            .expect("mounted");
        mount.layers = Some(MountLayers {
            document,
            popups: document + 10,
        });
    }

    let pointing = pointing(&world, ON_PAGE, None);
    assert_eq!(pointing.position(over, 0), Some([50.0, 40.0]), "drawn later, so higher");
    assert_eq!(pointing.position(under, 0), None, "drawn under the other");
}

#[test]
fn a_pointer_a_page_holds_stays_its_own_outside_the_mount() {
    let (mut world, host) = host_world();
    let page = mount(&mut world, host, "panel", PAGE);
    let past = [150.0, 90.0];
    assert_eq!(pointing(&world, past, None).position(page, 0), None);

    let held = pointing(&world, past, Some(page));
    assert_eq!(held.position(page, 0), Some([140.0, 80.0]));
    assert_eq!(
        held.position(host, 0),
        None,
        "the host is not offered a pointer the page holds"
    );

    let elsewhere = pointing(&world, ON_PAGE, Some(host));
    assert_eq!(elsewhere.position(page, 0), None, "nor the page one its host holds");
}

#[test]
fn a_modal_popup_keeps_every_canvas_behind_it_out_of_reach() {
    let (mut world, host) = host_world();
    let front = mount_routed_canvas(&mut world, FRONT, PRIMARY_WINDOW_ID, 1);
    settle_documents(&mut world);
    let panel = node_index(&world, host, "#panel");
    let lid = node_index(&world, front, "#lid");
    let reach = |world: &World| {
        let store = world.resource::<UIDocumentStore>();
        let modal = UIModalReach::read(world, &store, &canvases(world));
        let host_state = store.get(host).expect("mounted");
        let front_state = store.get(front).expect("mounted");
        let views = UIWorldViews::new(world);
        (
            modal.reaches(views.tree(host_state), host, panel),
            canvas_target_at(world, host_state, host, ON_PAGE, &modal),
            modal.reaches(views.tree(front_state), front, lid),
        )
    };
    assert_eq!(reach(&world), (true, Some(UICanvasTarget::Element(panel)), true));

    open(&mut world, front, "#lid", UIPopupAnchor::Point([150.0, 70.0]), true);

    assert_eq!(
        reach(&world),
        (false, None, true),
        "only the modal popup is in reach, on its own canvas or any other"
    );
}

/// What a press at `at` on the primary window lands on.
fn hit(world: &World, at: [f32; 2]) -> Option<UIWindowHit> {
    let store = world.resource::<UIDocumentStore>();
    hit_test_window(world, &store, PRIMARY_WINDOW_ID, at)
}

#[test]
fn a_press_lands_where_input_routes_it_and_reads_the_point_in_that_canvas() {
    let (mut world, host) = host_world();
    let page = mount(&mut world, host, "panel", PAGE);
    let target = node_index(&world, page, "#target");
    let cover = node_index(&world, host, "#cover");
    let scroller = node_index(&world, host, "#scroller");

    assert_eq!(
        hit(&world, ON_PAGE),
        Some(UIWindowHit {
            canvas: page,
            target: UICanvasTarget::Element(target),
            position: [50.0, 40.0],
        })
    );
    assert_eq!(
        hit(&world, ON_COVER).map(|hit| (hit.canvas, hit.target)),
        Some((host, UICanvasTarget::Element(cover))),
        "the host's box over the page takes the press"
    );
    let on_bar = hit(&world, ON_BAR);
    assert!(
        matches!(&on_bar, Some(UIWindowHit { canvas, target: UICanvasTarget::Scrollbar(bar), .. })
            if *canvas == host && bar.node == scroller),
        "a scrollbar stands in front of its box: {on_bar:?}"
    );
}

#[test]
fn a_press_passes_a_canvas_that_takes_nothing_there_to_the_one_behind() {
    let (mut world, host) = host_world();
    let page = mount(&mut world, host, "panel", PAGE);
    let front = mount_routed_canvas(&mut world, FRONT, PRIMARY_WINDOW_ID, 1);
    settle_documents(&mut world);
    let target = node_index(&world, page, "#target");
    let lid = node_index(&world, front, "#lid");

    assert_eq!(
        hit(&world, ON_PAGE).map(|hit| (hit.canvas, hit.target)),
        Some((page, UICanvasTarget::Element(target))),
        "the front canvas takes no pointer away from its lid"
    );
    assert_eq!(
        hit(&world, [5.0, 5.0]).map(|hit| (hit.canvas, hit.target)),
        Some((front, UICanvasTarget::Element(lid))),
        "and the first canvas that reaches something takes the press"
    );
}

#[test]
fn a_modal_popup_leaves_no_press_to_land_behind_it() {
    let (mut world, host) = host_world();
    mount(&mut world, host, "panel", PAGE);
    let front = mount_routed_canvas(&mut world, FRONT, PRIMARY_WINDOW_ID, 1);
    settle_documents(&mut world);
    let lid = node_index(&world, front, "#lid");

    open(&mut world, front, "#lid", UIPopupAnchor::Point([150.0, 70.0]), true);

    assert_eq!(hit(&world, ON_PAGE), None, "nothing behind the modal popup is in reach");
    assert_eq!(
        hit(&world, [160.0, 80.0]).map(|hit| (hit.canvas, hit.target)),
        Some((front, UICanvasTarget::Element(lid)))
    );
}

#[test]
fn a_point_that_is_no_number_or_a_window_with_no_canvas_lands_nowhere() {
    let (world, _) = host_world();
    let store = world.resource::<UIDocumentStore>();

    assert_eq!(
        hit_test_window(&world, &store, PRIMARY_WINDOW_ID, [f32::NAN, 5.0]),
        None
    );
    assert_eq!(
        hit_test_window(&world, &store, PRIMARY_WINDOW_ID, [5.0, f32::INFINITY]),
        None
    );
    assert_eq!(
        hit_test_window(&world, &store, acacia_core::engine::window_id_from_raw(9), [5.0, 5.0]),
        None,
        "a window holding no canvas"
    );
    assert!(hit_test_window(&world, &store, PRIMARY_WINDOW_ID, [5.0, 5.0]).is_some());
}
