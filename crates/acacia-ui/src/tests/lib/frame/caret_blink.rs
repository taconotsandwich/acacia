// The caret blinks the way Slint's text cursor does: shown for half a second,
// hidden for half a second, and shown again at once whenever it moves. A host
// that draws on demand sees each change only on a frame something asked for,
// so a focused field asks for one frame each half second and a canvas with
// nothing focused asks for none. No caret is drawn over selected text, and a
// window without focus draws none at all; neither asks for a frame.

use std::time::{Duration, Instant};

use super::*;
use acacia_window::{WindowEvent, WindowEventKind, WindowInputFrames};

const FIELD_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#f { display: block; width: 150px; height: 24px; }
#holder { width: 150px; height: 24px; }
</style></head><body><input id="f" value="abc"><div id="holder" tabindex="0"></div></body></html>"#;

const IN_FIELD: [f32; 2] = [10.0, 10.0];
const ON_HOLDER: [f32; 2] = [10.0, 34.0];
const AWAY: [f32; 2] = [100.0, 150.0];

/// How long the caret stays shown, and then hidden, in milliseconds.
const HALF_BLINK: u64 = 500;

/// The wait a frame asked the host for. The host keeps the deadline on the
/// wall clock, which runs on between the request and the look at it, so the
/// wait is known to lie between the time then left and that time with all
/// that passed around the request added.
#[derive(Debug)]
struct Asked {
    least: Duration,
    most: Duration,
}

impl Asked {
    const AT_ONCE: Self = Self {
        least: Duration::ZERO,
        most: Duration::ZERO,
    };

    /// The wait `demand` holds, asked for after `before`.
    fn since(before: Instant, demand: &acacia_app::FrameDemand) -> Option<Self> {
        demand.time_until_timed_update().map(|left| Self {
            least: left,
            most: left + before.elapsed(),
        })
    }

    fn is_for(&self, ms: u64) -> bool {
        (self.least..=self.most).contains(&Duration::from_millis(ms))
    }
}

/// What one frame did: whether the field painted a caret, and the wait it
/// asked the host for before the next frame.
#[derive(Debug)]
struct Ran {
    caret: bool,
    next: Option<Asked>,
}

impl Ran {
    #[track_caller]
    fn assert_shows_caret_for(&self, ms: u64, why: &str) {
        let asked = self.next.as_ref().is_some_and(|next| next.is_for(ms));
        assert!(self.caret && asked, "{why}: a caret for {ms} ms, got {self:?}");
    }

    #[track_caller]
    fn assert_shows_none_and_rests(&self, why: &str) {
        assert!(!self.caret && self.next.is_none(), "{why}: got {self:?}");
    }
}

/// The canvas on a clock that starts at zero, with the field's node.
fn field_canvas() -> (World, acacia_core::Entity, acacia_core::Entity) {
    let (mut world, entity) = input_canvas(FIELD_DOC, 200, 200);
    world.insert_resource(acacia_app::engine::TimeState::new().into_time());
    let input = node_index(&world, entity, "#f");
    (world, entity, input)
}

/// Run one whole frame `ms` after the last, under a host that runs a frame
/// only when asked to, after `drive` has reported the frame's input.
fn frame(
    world: &mut World,
    entity: acacia_core::Entity,
    input: acacia_core::Entity,
    ms: u64,
    drive: impl FnOnce(&mut World),
) -> Ran {
    acacia_app::engine::TimeState::of_mut(&mut world.resource_mut::<acacia_app::Time>())
        .advance_before_schedule(Duration::from_millis(ms));
    let demand = acacia_app::FrameDemand::new(
        acacia_app::FrameUpdateMode::OnDemand,
        acacia_app::FrameRenderMode::OnDemand,
    );
    // A new demand starts out asking for the first frame; this one is it.
    let _ = demand.take_work();
    world.insert_resource(demand.clone());
    drive(world);
    step_ui_input(world);
    ui_style_resolution_system(world);
    let before = Instant::now();
    ui_motion_frame_system(world);
    let blink = Asked::since(before, &demand);
    ui_layout_system(world);
    ui_text_shaping_system(world);
    ui_paint_system(world);
    let next = if demand.has_untimed_update_work() {
        Some(Asked::AT_ONCE)
    } else {
        // The host keeps the earliest request, so a later system that asks
        // for an earlier frame leaves less than the blink asked for.
        Asked::since(before, &demand).map(|end| match blink {
            Some(blink) => Asked {
                least: blink.least,
                most: blink.most.min(end.most),
            },
            None => end,
        })
    };
    let caret = canvas(world, entity).geometry_cache.get(input).is_some_and(|geometry| {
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
        let mut frames = world.resource_mut::<WindowInputFrames>();
        frames.begin_frame();
        frames.ingest(&WindowEvent {
            id: PRIMARY_WINDOW_ID,
            kind: WindowEventKind::Focused(focused),
        });
    }
}

/// Click the field at the start of the clock and release 16 ms later.
fn focus_field(world: &mut World, entity: acacia_core::Entity, input: acacia_core::Entity) -> Ran {
    let pressed = frame(world, entity, input, 0, pointer(IN_FIELD, &["LeftButton"]));
    assert!(pressed.caret, "a press that focuses a field shows its caret");
    frame(world, entity, input, 16, pointer(IN_FIELD, &[]))
}

/// Let the host run every frame asked for from `start` until `until`, in ms
/// since the blink began, and say when each ran and whether it painted a
/// caret. Each has to be asked for on the blink's next change.
fn run_host(
    world: &mut World,
    entity: acacia_core::Entity,
    input: acacia_core::Entity,
    start: u64,
    mut next: Option<Asked>,
    until: u64,
) -> Vec<(u64, bool)> {
    let mut now = start;
    let mut ran = Vec::new();
    while let Some(asked) = next {
        let wait = HALF_BLINK - now % HALF_BLINK;
        assert!(asked.is_for(wait), "{wait} ms are left at {now} ms, got {asked:?}");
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
    released.assert_shows_caret_for(
        484,
        "a release that moves nothing leaves the blink where the press started it",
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
    moved.assert_shows_caret_for(HALF_BLINK, "a moved caret shows for a whole half second");
}

#[test]
fn a_canvas_with_nothing_focused_asks_for_no_frame() {
    let (mut world, entity, input) = field_canvas();
    let pressed = frame(&mut world, entity, input, 0, pointer(AWAY, &["LeftButton"]));
    let released = frame(&mut world, entity, input, 16, pointer(AWAY, &[]));
    assert!(pressed.next.is_none(), "a press on nothing asks for no frame");
    assert!(released.next.is_none(), "nothing focused, nothing blinks");

    let released = focus_field(&mut world, entity, input);
    assert!(released.next.is_some(), "a focused caret blinks");
    let pressed = frame(&mut world, entity, input, 100, pointer(ON_HOLDER, &["LeftButton"]));
    let away = frame(&mut world, entity, input, 16, pointer(ON_HOLDER, &[]));
    assert_eq!(
        canvas(&world, entity).focused_node,
        Some(node_index(&world, entity, "#holder")),
        "a press on an element that holds focus takes it from the field"
    );
    for ran in [pressed, away] {
        ran.assert_shows_none_and_rests("a field that lost focus draws no caret, and nothing asks for a frame");
    }
}

#[test]
fn selected_text_draws_no_caret_and_asks_for_no_frame() {
    let (mut world, entity, input) = field_canvas();
    focus_field(&mut world, entity, input);
    let selected = frame(&mut world, entity, input, 100, keys(&["ShiftLeft", "End"]));
    assert!(
        !canvas(&world, entity).selection(&world).is_empty(),
        "shift and End select to the end"
    );
    selected.assert_shows_none_and_rests("a selection shows no caret, so nothing blinks");
    let released = frame(&mut world, entity, input, 100, keys(&[]));
    released.assert_shows_none_and_rests("the selection outlasts the keys that made it");
    let collapsed = frame(&mut world, entity, input, 100, keys(&["End"]));
    collapsed.assert_shows_caret_for(
        HALF_BLINK,
        "collapsing the selection brings the caret back for a whole half second",
    );
}

#[test]
fn a_window_without_focus_draws_no_caret_and_asks_for_no_frame() {
    let (mut world, entity, input) = field_canvas();
    focus_field(&mut world, entity, input);
    let lost = frame(&mut world, entity, input, 100, window_focus(false));
    lost.assert_shows_none_and_rests("a window in the background shows no caret and keeps no blink going");
    let back = frame(&mut world, entity, input, 1000, window_focus(true));
    back.assert_shows_caret_for(
        HALF_BLINK,
        "a window brought back shows its caret for a whole half second",
    );
}
