// A mount is set through `set_canvas_mount`, which refuses one that would
// draw a canvas inside itself, the way a document is never a frame of its own.

use super::*;
use acacia_ui_mount::canvas::{UiCanvasMountRefusal, set_canvas_mount};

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

#[test]
fn a_direct_self_mount_is_resolved_as_an_unmounted_canvas() {
    let (mut world, host) = host_world();
    let panel = element(&world, host, "panel");
    world.add_component(
        host,
        UICanvasMount {
            host,
            element: panel,
        },
    );
    frame(&mut world);

    assert!(canvas(&world, host).mount.is_none());
    assert_eq!(layout_size(&world, host), Some([800.0, 600.0]));
    assert!(
        world
            .resource::<UiOverlayDrawList>()
            .entries
            .iter()
            .any(|entry| entry.entity == host),
        "a refused mount leaves the canvas at the top level"
    );
    assert!(
        mount_of(&world, host).is_some(),
        "authored data stays intact"
    );
}

#[test]
fn a_direct_cycle_unmounts_every_member_and_repair_restores_the_chain() {
    let (mut world, host) = host_world();
    let panel = element(&world, host, "panel");
    let child = mount_child(&mut world, host, panel);
    let fill = element(&world, child, "fill");
    let inner = mount_child(&mut world, child, fill);
    let inner_fill = element(&world, inner, "fill");
    let (diagnostics, _guard) = Diagnostics::capture();
    world.add_component(
        host,
        UICanvasMount {
            host: inner,
            element: inner_fill,
        },
    );

    for _ in 0..3 {
        frame(&mut world);
        for entity in [host, child, inner] {
            assert!(canvas(&world, entity).mount.is_none(), "{entity:?}");
        }
    }
    assert_eq!(diagnostics.cycles(), 1, "all members report the same cycle");

    set_canvas_mount(&mut world, host, None).unwrap();
    frame(&mut world);
    assert_eq!(layout_size(&world, child), Some([376.0, 276.0]));
    assert_eq!(layout_size(&world, inner), Some([376.0, 276.0]));
    assert_eq!(canvas(&world, child).mount.unwrap().target.host, host);
    assert_eq!(canvas(&world, inner).mount.unwrap().target.host, child);
}

#[derive(Clone, Default)]
struct Diagnostics(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

impl std::io::Write for Diagnostics {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Diagnostics {
    fn capture() -> (Self, tracing::subscriber::DefaultGuard) {
        let diagnostics = Self::default();
        let writer = diagnostics.clone();
        let guard = tracing::subscriber::set_default(
            tracing_subscriber::fmt()
                .without_time()
                .with_ansi(false)
                .with_writer(move || writer.clone())
                .finish(),
        );
        (diagnostics, guard)
    }

    fn cycles(&self) -> usize {
        String::from_utf8(self.0.lock().unwrap().clone())
            .unwrap()
            .matches("refused canvas mount cycle")
            .count()
    }
}

#[test]
fn direct_mount_cycles_report_once_each_until_repaired() {
    let (mut world, host) = host_world();
    let panel = element(&world, host, "panel");
    let child = mount_child(&mut world, host, panel);
    let fill = element(&world, child, "fill");
    let (diagnostics, _guard) = Diagnostics::capture();
    world.add_component(
        host,
        UICanvasMount {
            host,
            element: panel,
        },
    );
    world.add_component(
        child,
        UICanvasMount {
            host: child,
            element: fill,
        },
    );
    for _ in 0..3 {
        frame(&mut world);
    }
    assert_eq!(diagnostics.cycles(), 2, "one diagnostic per disjoint cycle");

    set_canvas_mount(&mut world, host, None).unwrap();
    frame(&mut world);
    assert_eq!(diagnostics.cycles(), 2);
    world.add_component(
        host,
        UICanvasMount {
            host,
            element: panel,
        },
    );
    frame(&mut world);
    assert_eq!(diagnostics.cycles(), 3, "a repaired cycle can recur");
}
