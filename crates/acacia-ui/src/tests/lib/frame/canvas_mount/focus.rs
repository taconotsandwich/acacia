// Tab walks the window, not one canvas: a canvas mounted at an element is
// walked where that element is in its host's order, after what the element
// holds, and Tab goes on out of it to whatever the host wrote next.

use super::input::{input_world_of, press, settle};
use super::*;

/// A box before a panel, a box inside the panel, and a box after it.
const TAB_HOST: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#before { position: absolute; left: 0; top: 0; width: 40px; height: 20px; }
#panel { position: absolute; left: 100px; top: 100px; width: 300px; height: 200px; }
#inside { width: 40px; height: 20px; }
#after { position: absolute; left: 500px; top: 0; width: 40px; height: 20px; }
</style></head><body><div id="before" focusable></div><div id="panel"><div id="inside" focusable></div></div><div id="after" focusable></div></body></html>"#;

/// Two boxes the mounted canvas holds, below where the host's `#inside` is.
const TAB_CHILD: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#first { position: absolute; left: 0; top: 50px; width: 40px; height: 20px; }
#second { position: absolute; left: 50px; top: 50px; width: 40px; height: 20px; }
</style></head><body><div id="first" focusable></div><div id="second" focusable></div></body></html>"#;

/// On the host's `#before`.
const ON_BEFORE: [f32; 2] = [20.0, 10.0];

/// A host of [`TAB_HOST`] with a canvas of [`TAB_CHILD`] mounted at its
/// `#panel`.
fn tab_world() -> (World, acacia_core::Entity, acacia_core::Entity) {
    let (mut world, host) = input_world_of(TAB_HOST);
    let panel = element(&world, host, "panel");
    let child = world.spawn();
    world.add_component(child, overlay(loaded(TAB_CHILD), OTHER_WINDOW));
    world.add_component(
        child,
        UICanvasMount {
            host,
            element: panel,
        },
    );
    settle(&mut world);
    (world, host, child)
}

/// Tap `key` with `held` down, the pointer parked on the host's body.
fn tap(world: &mut World, held: &[&str], key: &str) {
    let mut down: Vec<&str> = held.to_vec();
    down.push(key);
    for keys in [down.as_slice(), held] {
        let frames = world.resource_mut::<acacia_window::WindowInputFrames>();
        frames.begin_frame();
        frames.drive_pointer(PRIMARY_WINDOW_ID, [700.0, 500.0], &[]);
        window_keys(world, PRIMARY_WINDOW_ID, keys);
        route_frame(world);
    }
}

/// Which canvas holds the window's focus and on what, with every other canvas
/// holding none.
fn holder(world: &World, canvases: [acacia_core::Entity; 2]) -> Option<(acacia_core::Entity, u32)> {
    let held: Vec<(acacia_core::Entity, u32)> = canvases
        .into_iter()
        .filter_map(|canvas| Some((canvas, focused(world, canvas)?)))
        .collect();
    assert!(
        held.len() <= 1,
        "one element holds a window's focus: {held:?}"
    );
    held.first().copied()
}

#[test]
fn tab_walks_into_a_mounted_canvas_at_its_element_and_back_out() {
    let (mut world, host, child) = tab_world();
    let before = node_index(&world, host, "#before");
    let inside = node_index(&world, host, "#inside");
    let after = node_index(&world, host, "#after");
    let first = node_index(&world, child, "#first");
    let second = node_index(&world, child, "#second");
    press(&mut world, ON_BEFORE);
    assert_eq!(holder(&world, [host, child]), Some((host, before)));

    let mut walked = Vec::new();
    for _ in 0..5 {
        tap(&mut world, &[], "Tab");
        walked.push(holder(&world, [host, child]));
    }
    assert_eq!(
        walked,
        [
            Some((host, inside)),
            Some((child, first)),
            Some((child, second)),
            Some((host, after)),
            Some((host, before)),
        ],
        "the mounted canvas is walked after what its element holds, and the \
         walk wraps at the window's ends"
    );
}

#[test]
fn shift_tab_walks_through_a_mounted_canvas_the_other_way() {
    let (mut world, host, child) = tab_world();
    let before = node_index(&world, host, "#before");
    let inside = node_index(&world, host, "#inside");
    let after = node_index(&world, host, "#after");
    let first = node_index(&world, child, "#first");
    let second = node_index(&world, child, "#second");
    press(&mut world, ON_BEFORE);

    let mut walked = Vec::new();
    for _ in 0..5 {
        tap(&mut world, &["ShiftLeft"], "Tab");
        walked.push(holder(&world, [host, child]));
    }
    assert_eq!(
        walked,
        [
            Some((host, after)),
            Some((child, second)),
            Some((child, first)),
            Some((host, inside)),
            Some((host, before)),
        ]
    );
}
