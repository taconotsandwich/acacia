// A mount is set through `set_canvas_mount`, which refuses one that would
// draw a canvas inside itself, the way a document is never a frame of its own.

use super::*;
use crate::canvas::{set_canvas_mount, UiCanvasMountRefusal};

/// The mount of whatever `entity` carries.
fn mount_of(world: &World, entity: acacia_core::Entity) -> Option<UICanvasMount> {
    world
        .get_component::<UICanvasMount>(entity)
        .map(|mount| *mount)
}

#[test]
fn a_canvas_is_never_mounted_inside_itself() {
    let (mut world, host) = host_world();
    let panel = element(&world, host, "panel");
    let child = mount_child(&mut world, host, panel);
    let fill = element(&world, child, "fill");
    let at = |host, element| Some(UICanvasMount { host, element });

    for (canvas, mount, why) in [
        (host, at(host, panel), "a canvas mounted at its own element"),
        (
            host,
            at(child, fill),
            "a host mounted in the canvas it holds",
        ),
        (child, at(child, fill), "a mounted canvas moved into itself"),
    ] {
        assert_eq!(
            set_canvas_mount(&mut world, canvas, mount),
            Err(UiCanvasMountRefusal::Cycle),
            "{why}"
        );
    }
    assert_eq!(mount_of(&world, host), None);
    assert_eq!(
        mount_of(&world, child),
        at(host, panel),
        "a refused mount leaves the one the canvas had"
    );
    frame(&mut world);
    assert_eq!(layout_size(&world, child), Some([376.0, 276.0]));
}

#[test]
fn a_canvas_is_mounted_at_an_element_of_a_live_canvas() {
    let (mut world, host) = host_world();
    let panel = element(&world, host, "panel");
    let child = world.spawn();
    world.add_component(child, overlay(loaded(CHILD_DOC), OTHER_WINDOW));
    let plain = world.spawn();
    let gone = world.spawn();
    assert!(world.despawn(gone));
    let at = |host, element| Some(UICanvasMount { host, element });

    for (canvas, mount, refusal) in [
        (
            child,
            at(plain, panel),
            UiCanvasMountRefusal::HostNotACanvas,
        ),
        (child, at(gone, panel), UiCanvasMountRefusal::HostNotACanvas),
        (
            child,
            at(host, UiElementId::NONE),
            UiCanvasMountRefusal::NoElement,
        ),
        (plain, at(host, panel), UiCanvasMountRefusal::NotACanvas),
        (gone, None, UiCanvasMountRefusal::NotACanvas),
    ] {
        assert_eq!(set_canvas_mount(&mut world, canvas, mount), Err(refusal));
    }
    assert_eq!(mount_of(&world, child), None);
    assert_eq!(mount_of(&world, plain), None);

    assert_eq!(set_canvas_mount(&mut world, child, at(host, panel)), Ok(()));
    frame(&mut world);
    assert_eq!(layout_size(&world, child), Some([376.0, 276.0]));
    assert_eq!(set_canvas_mount(&mut world, child, None), Ok(()));
    assert_eq!(mount_of(&world, child), None);
}

#[test]
fn a_loop_of_mounts_set_some_other_way_is_walked_round_once() {
    let (mut world, host) = host_world();
    let panel = element(&world, host, "panel");
    let [first, second] = [(); 2].map(|()| {
        let canvas = world.spawn();
        world.add_component(canvas, overlay(loaded(CHILD_DOC), OTHER_WINDOW));
        canvas
    });
    world.add_component(
        first,
        UICanvasMount {
            host: second,
            element: panel,
        },
    );
    world.add_component(
        second,
        UICanvasMount {
            host: first,
            element: panel,
        },
    );

    assert_eq!(
        set_canvas_mount(
            &mut world,
            host,
            Some(UICanvasMount {
                host: first,
                element: panel
            })
        ),
        Ok(()),
        "the host is on no loop through itself"
    );
}
