// The caret blinks the way Slint's text cursor does: shown for half a second,
// hidden for half a second, and shown again at once whenever it moves. A host
// that draws on demand sees each change only on a frame something asked for,
// so a focused field asks for one frame each half second and a canvas with
// nothing focused asks for none. No caret is drawn over selected text, and a
// window without focus draws none at all; neither asks for a frame.

use super::*;
use acacia_window::{WindowEvent, WindowEventKind, WindowInputFrames};

const FIELD_DOC: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#f { width: 150px; height: 24px; }
#holder { width: 150px; height: 24px; }
</style></head><body><input id="f" value="abc"><div id="holder" tab-index="0"></div></body></html>"#;

const IN_FIELD: [f32; 2] = [10.0, 10.0];
const ON_HOLDER: [f32; 2] = [10.0, 34.0];
const AWAY: [f32; 2] = [100.0, 150.0];

/// What one frame did: whether the field painted a caret, and when it asked
/// the host for the next frame, in whole milliseconds from its own start.
#[derive(Debug, PartialEq)]
struct Ran {
    caret: bool,
    next: Option<u64>,
}

/// The canvas on a clock that starts at zero, with the field's node.
fn field_canvas() -> (World, acacia_core::Entity, u32) {
    let (mut world, entity) = input_canvas(FIELD_DOC, 200, 200);
    world.insert_resource(acacia_app::Time::new());
    let input = node_index(&world, entity, "#f");
    (world, entity, input)
}

/// Run one whole frame `ms` after the last, under a host that runs a frame
/// only when asked to, after `drive` has reported the frame's input.
fn frame(
    world: &mut World,
    entity: acacia_core::Entity,
    input: u32,
    ms: u64,
    drive: impl FnOnce(&mut World),
) -> Ran {
    world
        .resource_mut::<acacia_app::Time>()
        .advance_before_schedule(std::time::Duration::from_millis(ms));
    let demand = acacia_app::FrameDemand::new(
        acacia_app::FrameUpdateMode::OnDemand,
        acacia_app::FrameRenderMode::OnDemand,
    );
    // A new demand starts out asking for the first frame; this one is it.
    let _ = demand.take_work();
    world.insert_resource(demand.clone());
    drive(world);
    ui_input_system(world);
    ui_style_resolution_system(world);
    ui_transition_system(world);
    ui_motion_frame_system(world);
    ui_layout_system(world);
    ui_text_shaping_system(world);
    ui_paint_system(world);
    let next = if demand.has_update_work() {
        Some(0)
    } else {
        demand
            .time_until_timed_frame()
            .map(|wait| (wait.as_secs_f64() * 1000.0).round() as u64)
    };
    let caret = canvas(world, entity)
        .geometry_cache
        .get(input)
        .is_some_and(|geometry| {
            geometry
                .control_rects
                .iter()
                .any(|rect| (rect.size[0] - 1.5).abs() < 0.01)
        });
    Ran { caret, next }
}

fn pointer(at: [f32; 2], buttons: &'static [&'static str]) -> impl FnOnce(&mut World) {
    move |world| drive_window_pointer(world, at, buttons)
}

fn keys(held: &'static [&'static str]) -> impl FnOnce(&mut World) {
    move |world| {
        drive_window_pointer(world, IN_FIELD, &[]);
        window_keys(world, PRIMARY_WINDOW_ID, held);
    }
}

fn window_focus(focused: bool) -> impl FnOnce(&mut World) {
    move |world| {
        let frames = world.resource_mut::<WindowInputFrames>();
        frames.begin_frame();
        frames.ingest(&WindowEvent {
            id: PRIMARY_WINDOW_ID,
            kind: WindowEventKind::Focused(focused),
        });
    }
}

/// Click the field at the start of the clock and release 16 ms later.
fn focus_field(world: &mut World, entity: acacia_core::Entity, input: u32) -> Ran {
    let pressed = frame(world, entity, input, 0, pointer(IN_FIELD, &["LeftButton"]));
    assert!(
        pressed.caret,
        "a press that focuses a field shows its caret"
    );
    frame(world, entity, input, 16, pointer(IN_FIELD, &[]))
}

/// Let the host run every frame asked for until `until` ms have passed since
/// `start`, and say when each ran and whether it painted a caret.
fn run_host(
    world: &mut World,
    entity: acacia_core::Entity,
    input: u32,
    start: u64,
    mut next: Option<u64>,
    until: u64,
) -> Vec<(u64, bool)> {
    let mut now = start;
    let mut ran = Vec::new();
    while let Some(wait) = next {
        // A frame asked for at once comes at the next display refresh.
        let wait = wait.max(16);
        if now + wait > until {
            break;
        }
        now += wait;
        let frame = frame(world, entity, input, wait, pointer(IN_FIELD, &[]));
        ran.push((now, frame.caret));
        next = frame.next;
    }
    ran
}

#[test]
fn a_focused_field_asks_for_one_frame_each_half_second_and_blinks_its_caret() {
    let (mut world, entity, input) = field_canvas();
    let released = focus_field(&mut world, entity, input);
    assert_eq!(
        released,
        Ran {
            caret: true,
            next: Some(484)
        },
        "a release that moves nothing leaves the blink where the press started it"
    );
    assert_eq!(
        run_host(&mut world, entity, input, 16, released.next, 3000),
        vec![
            (500, false),
            (1000, true),
            (1500, false),
            (2000, true),
            (2500, false),
            (3000, true),
        ],
        "six frames in three seconds, each on a change of the caret"
    );
}

#[test]
fn moving_the_caret_shows_it_at_once_and_restarts_the_blink() {
    let (mut world, entity, input) = field_canvas();
    let released = focus_field(&mut world, entity, input);
    let ran = run_host(&mut world, entity, input, 16, released.next, 500);
    assert_eq!(ran, vec![(500, false)]);
    let moved = frame(&mut world, entity, input, 100, keys(&["End"]));
    assert_eq!(
        moved,
        Ran {
            caret: true,
            next: Some(500)
        },
        "a moved caret shows for a whole half second"
    );
}

#[test]
fn a_canvas_with_nothing_focused_asks_for_no_frame() {
    let (mut world, entity, input) = field_canvas();
    let pressed = frame(&mut world, entity, input, 0, pointer(AWAY, &["LeftButton"]));
    let released = frame(&mut world, entity, input, 16, pointer(AWAY, &[]));
    assert_eq!(pressed.next, None, "a press on nothing asks for no frame");
    assert_eq!(released.next, None, "nothing focused, nothing blinks");

    let released = focus_field(&mut world, entity, input);
    assert!(released.next.is_some(), "a focused caret blinks");
    let pressed = frame(
        &mut world,
        entity,
        input,
        100,
        pointer(ON_HOLDER, &["LeftButton"]),
    );
    let away = frame(&mut world, entity, input, 16, pointer(ON_HOLDER, &[]));
    assert_eq!(
        canvas(&world, entity).focused_node,
        Some(node_index(&world, entity, "#holder")),
        "a press on an element that holds focus takes it from the field"
    );
    assert_eq!(
        (pressed, away),
        (
            Ran {
                caret: false,
                next: None
            },
            Ran {
                caret: false,
                next: None
            }
        ),
        "a field that lost focus draws no caret, and nothing asks for a frame"
    );
}

#[test]
fn selected_text_draws_no_caret_and_asks_for_no_frame() {
    let (mut world, entity, input) = field_canvas();
    focus_field(&mut world, entity, input);
    let selected = frame(&mut world, entity, input, 100, keys(&["LeftShift", "End"]));
    assert!(
        !canvas(&world, entity).selection().is_empty(),
        "shift and End select to the end"
    );
    assert_eq!(
        selected,
        Ran {
            caret: false,
            next: None
        },
        "a selection shows no caret, so nothing blinks"
    );
    let released = frame(&mut world, entity, input, 100, keys(&[]));
    assert_eq!(
        released,
        Ran {
            caret: false,
            next: None
        },
        "the selection outlasts the keys that made it"
    );
    let collapsed = frame(&mut world, entity, input, 100, keys(&["End"]));
    assert_eq!(
        collapsed,
        Ran {
            caret: true,
            next: Some(500)
        },
        "collapsing the selection brings the caret back for a whole half second"
    );
}

#[test]
fn a_window_without_focus_draws_no_caret_and_asks_for_no_frame() {
    let (mut world, entity, input) = field_canvas();
    focus_field(&mut world, entity, input);
    let lost = frame(&mut world, entity, input, 100, window_focus(false));
    assert_eq!(
        lost,
        Ran {
            caret: false,
            next: None
        },
        "a window in the background shows no caret and keeps no blink going"
    );
    let back = frame(&mut world, entity, input, 1000, window_focus(true));
    assert_eq!(
        back,
        Ran {
            caret: true,
            next: Some(500)
        },
        "a window brought back shows its caret for a whole half second"
    );
}
