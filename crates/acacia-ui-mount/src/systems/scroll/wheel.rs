//! What a wheel does to the boxes it turns over, the way Slint's Flickable
//! does it.
//!
//! Every report arrives with the phase of the gesture that sent it. A wheel
//! that clicks through notches reports each notch as `Moved` with no gesture
//! open, and the box glides the notch's distance over [`GLIDE`], slowing evenly
//! to rest; a notch that arrives mid-glide adds what the glide had left. A
//! trackpad opens a gesture with `Started`: the box it lands on holds it,
//! follows each `Moved` as it comes, and flings on `Ended` at the speed the
//! fingers last moved, slowing by [`DECELERATION`] until it rests or reaches
//! its end. `Cancelled`, which is what a host that knows no phases sends, puts
//! the box there at once. A `Started` that already moves is the notch the
//! Slint editor hands on as `Cancelled`, and here the box that takes it also
//! holds the gesture it opens, where Slint's hook left that gesture unheld.
//!
//! Which box takes a report is decided the way Slint decides it. An outer box
//! that moved for the wheel within [`INTERCEPT`] keeps it from the boxes
//! inside while the pointer stays put. Otherwise the innermost box under the
//! pointer is offered it first and every box holding that one after it. A box
//! takes a report it moves for, and goes on taking reports for [`HOLD`] after
//! it last moved, so a wheel that runs a box into its end does not spill onto
//! the box behind at once; a report along an axis the box cannot scroll at all
//! leaves it straight away. Slint's Flickable refreshes that hold on every
//! report, moved or not, so a box at its end keeps the wheel for as long as
//! the wheel turns; here only a movement refreshes it, which is what Slint's
//! own comment says the hold is for. `overscroll-behavior` still decides
//! whether a report a box refused carries on to the boxes holding it.
//!
//! A canvas mounted at an element of another is drawn inside the boxes that
//! hold the element, the way a component embedded in a Flickable is inside
//! it, so those boxes come after its own on the way out, and all of them are
//! asked as one path.
//!
//! A bar the wheel turns over takes the movement along its own axis at once,
//! as the platform reported it, before Shift turns it across. Anything else
//! falls through to the box the bar belongs to.
//!
//! A touch pan that lifts while it drags flings its box on the same curve
//! ([`touch`]), and a box that moved says once when it comes to rest
//! ([`rest`]).

use std::collections::BTreeMap;

use acacia_core::Entity;
use acacia_window::WindowWheelPhase;

use crate::mounted::{MountedUiInstance, UiDocumentStore};

use super::{AXES, ScrollArea, area, behavior, scroll_to};

pub mod rest;
pub mod touch;

/// How long one notch of a wheel glides for, in seconds.
const GLIDE: f64 = 0.18;
/// How long a programmatic smooth scroll animates for, in seconds.
const SMOOTH_DURATION: f64 = 0.25;
/// How fast a flung box slows, in logical pixels per second per second.
const DECELERATION: f32 = 2000.0;
/// How long an outer box that moved for the wheel keeps it from the boxes
/// inside it, in seconds.
const INTERCEPT: f64 = 0.8;
/// How long a box that moved for the wheel goes on taking it once it cannot
/// move, in seconds.
const HOLD: f64 = 0.4;
/// How far the pointer may stray, squared in logical pixels, before a box lets
/// the wheel go.
const STRAY_SQUARED: f32 = 4.0;
/// How recent the gesture's last movement must be, in seconds, for lifting the
/// fingers to fling.
const FLING_WINDOW: f64 = 0.1;
/// How many of a gesture's latest movements its fling is measured over.
const SAMPLES: usize = 5;

/// One wheel report, in the terms a box reads it in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WheelTurn {
    pub phase: WindowWheelPhase,
    /// How far the report carries content, in logical pixels, with the
    /// platform's sign: positive moves the content right and down.
    pub travel: [f32; 2],
}

/// A canvas a wheel report reaches: the element it reaches there, and where
/// the pointer is in that canvas's space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reach {
    pub canvas: Entity,
    pub node: u32,
    pub position: [f32; 2],
}

/// What the boxes on one canvas remember between wheel reports, by node.
pub(crate) type WheelBoxes = BTreeMap<u32, WheelBox>;

/// What one box remembers between wheel reports, touch pans, and the frames
/// it moves on.
#[derive(Clone, Debug, Default)]
pub(crate) struct WheelBox {
    /// Whether the box holds a trackpad gesture until the fingers lift.
    captured: bool,
    /// Whether the box holds a touch pan that moved it until its finger
    /// lifts.
    panned: bool,
    /// When and where the box last took the wheel.
    latch: Option<(f64, [f32; 2])>,
    /// The gesture's latest movements, oldest first: when each arrived and
    /// how far it moved the offset.
    recent: Vec<(f64, [f32; 2])>,
    /// The glide or fling the box is in.
    motion: Option<Motion>,
    /// Whether the box moved after it last said it came to rest.
    unsettled: bool,
    /// Whether the box has a deferred scroll-snap adjustment pending gesture end.
    needs_snap: bool,
}

impl WheelBox {
    fn idle(&self) -> bool {
        !self.captured
            && !self.panned
            && !self.unsettled
            && !self.needs_snap
            && self.latch.is_none()
            && self.recent.is_empty()
            && self.motion.is_none()
    }

    /// Remember that the gesture holding the box moved its offset by `moved`
    /// at `now`, keeping the latest [`SAMPLES`] of them.
    fn sample(&mut self, now: f64, moved: [f32; 2]) {
        if self.recent.len() == SAMPLES {
            self.recent.remove(0);
        }
        self.recent.push((now, moved));
    }

    /// Whether the box took the wheel less than `window` seconds before `now`,
    /// with the pointer where it is still.
    fn holds(&self, window: f64, position: [f32; 2], now: f64) -> bool {
        self.latch.is_some_and(|(when, at)| {
            let stray = [position[0] - at[0], position[1] - at[1]];
            now - when < window && stray[0] * stray[0] + stray[1] * stray[1] < STRAY_SQUARED
        })
    }

    /// How fast the gesture was moving the offset, in pixels per second: what
    /// every movement but the oldest covered, over the time since the oldest.
    fn velocity(&self) -> [f32; 2] {
        let (Some(first), Some(last)) = (self.recent.first(), self.recent.last()) else {
            return [0.0, 0.0];
        };
        let span = (last.0 - first.0) as f32;
        if span <= 0.0 {
            return [0.0, 0.0];
        }
        let covered = self.recent[1..]
            .iter()
            .fold([0.0, 0.0], |sum, (_, moved)| [sum[0] + moved[0], sum[1] + moved[1]]);
        covered.map(|distance| distance / span)
    }
}

/// A box moving on its own, along each axis that has a curve.
#[derive(Clone, Copy, Debug)]
struct Motion {
    start: f64,
    from: [f32; 2],
    curves: [Option<AxisMotion>; 2],
    /// The offset the motion last put the box at. A box found anywhere else
    /// was moved by something else, which ends the motion.
    wrote: [f32; 2],
    /// Whether a notch arriving mid-motion adds what the motion has left: a
    /// glide does, until the box refuses a report.
    merges: bool,
    /// Whether this motion is a CSS `scroll-behavior: smooth` animation that
    /// also ticks during `ui_motion_frame_system` when input isn't routing.
    smooth: bool,
}

impl Motion {
    fn new(now: f64, from: [f32; 2], curves: [Option<AxisMotion>; 2], merges: bool, smooth: bool) -> Option<Self> {
        curves.iter().any(Option::is_some).then_some(Self {
            start: now,
            from,
            curves,
            wrote: from,
            merges,
            smooth,
        })
    }

    /// When the longest of its curves comes to rest.
    fn end(&self) -> f64 {
        self.curves
            .iter()
            .flatten()
            .map(|curve| self.start + curve.duration())
            .fold(self.start, f64::max)
    }
}

/// How one axis of a motion covers ground, in offset pixels.
#[derive(Clone, Copy, Debug)]
struct AxisMotion {
    duration: f64,
    distance: f32,
}

impl AxisMotion {
    /// Covers `distance` over [`GLIDE`], slowing quadratically to rest.
    fn glide(distance: f32) -> Self {
        Self {
            duration: GLIDE,
            distance,
        }
    }

    /// Covers `distance` over [`SMOOTH_DURATION`], slowing quadratically to rest.
    fn smooth(distance: f32) -> Self {
        Self {
            duration: SMOOTH_DURATION,
            distance,
        }
    }

    /// Leaves at `velocity` and slows by [`DECELERATION`] until at rest.
    fn fling(velocity: f32) -> Self {
        let duration = f64::from(velocity.abs() / DECELERATION);
        Self {
            duration,
            distance: 0.5 * velocity * duration as f32,
        }
    }

    fn duration(self) -> f64 {
        self.duration
    }

    /// How far the motion has carried the offset `elapsed` seconds in.
    fn covered(self, elapsed: f64) -> f32 {
        if self.duration <= 0.0 {
            return 0.0;
        }
        let u = (elapsed / self.duration).clamp(0.0, 1.0) as f32;
        self.distance * acacia_curve::Ease::OutQuad.evaluate(u)
    }

    /// How far the motion still has to go `elapsed` seconds in.
    fn remaining(self, elapsed: f64) -> f32 {
        self.distance - self.covered(elapsed)
    }
}

/// One report as a box is offered it.
#[derive(Clone, Copy)]
struct Report {
    phase: WindowWheelPhase,
    /// The travel as a box reads it, with Shift turning it across.
    travel: [f32; 2],
    /// Where the pointer is, in canvas space.
    position: [f32; 2],
    now: f64,
}

/// Carry every gliding or flung box on `state` to where its motion has
/// reached at `now`, and report the pixels each moved by. A motion ends once
/// it has run its course, once its box can go no further, or once something
/// else has moved its box.
pub fn tick(state: &mut MountedUiInstance, now: f64) -> Vec<(u32, [f32; 2])> {
    tick_matching(state, now, false)
}

/// Step active CSS `scroll-behavior: smooth` animations during `ui_motion_frame_system`.
pub(crate) fn tick_smooth(state: &mut MountedUiInstance, now: f64) -> Vec<(u32, [f32; 2])> {
    tick_matching(state, now, true)
}

fn tick_matching(state: &mut MountedUiInstance, now: f64, only_smooth: bool) -> Vec<(u32, [f32; 2])> {
    let mut moved = Vec::new();
    let running: Vec<(u32, Motion)> = state
        .wheel_boxes
        .iter()
        .filter_map(|(&node, held)| {
            let motion = held.motion?;
            (!only_smooth || motion.smooth).then_some((node, motion))
        })
        .collect();
    for (node, mut motion) in running {
        let goes_on = advance(state, node, &mut motion, now, &mut moved);
        if let Some(held) = state.wheel_boxes.get_mut(&node) {
            held.motion = goes_on.then_some(motion);
        }
    }
    state.wheel_boxes.retain(|_, held| {
        held.latch = held.latch.filter(|(when, _)| now - when < INTERCEPT);
        !held.idle()
    });
    moved
}

/// Mark `node` as needing scroll-snap settlement once any active drag/pan ends.
pub(crate) fn mark_needs_snap(state: &mut MountedUiInstance, node: u32) {
    if super::snap::snap_axes(state.view().style(node)).is_some() {
        state.wheel_boxes.entry(node).or_default().needs_snap = true;
    }
}

/// Start a CSS `scroll-behavior: smooth` animation on `node` from `from` to `wanted`.
pub(crate) fn start_smooth(state: &mut MountedUiInstance, node: u32, from: [f32; 2], wanted: [f32; 2]) {
    let curves = AXES.map(|axis| {
        let distance = wanted[axis] - from[axis];
        (distance.abs() > 0.01).then_some(AxisMotion::smooth(distance))
    });
    let now = state.scroll_clock_secs;
    if let Some(motion) = Motion::new(now, from, curves, false, true) {
        let held = state.wheel_boxes.entry(node).or_default();
        held.motion = Some(motion);
        held.needs_snap = false;
        held.unsettled = true;
    }
}

/// Snap any box whose drag/pan/trackpad gesture has ended and is no longer held.
pub(crate) fn snap_idle(state: &mut MountedUiInstance) -> Vec<(u32, [f32; 2])> {
    let grabbed = state.scrollbar_grab.map(|grab| grab.node);
    let pending: Vec<u32> = state
        .wheel_boxes
        .iter()
        .filter_map(|(&node, held)| {
            let holding = held.captured || held.panned || held.motion.is_some() || grabbed == Some(node);
            (!holding && held.needs_snap).then_some(node)
        })
        .collect();
    let mut moved = Vec::new();
    for node in pending {
        if let Some(held) = state.wheel_boxes.get_mut(&node) {
            held.needs_snap = false;
        }
        let Some(area) = area(state.scroll_view(), node) else {
            continue;
        };
        let snapped = super::snap::snap_offset(
            state.scroll_view(),
            node,
            &area,
            area.offset,
            super::snap::SnapIntent::ReSnap,
        );
        if snapped != area.offset {
            if state.view().style(node).scroll_behavior == acacia_ui_style::ScrollBehavior::Smooth {
                start_smooth(state, node, area.offset, snapped);
            } else {
                put(state, node, snapped, &mut moved);
            }
        }
    }
    moved
}

/// Put `node` where `motion` has reached at `now`, and say whether the motion
/// goes on.
fn advance(
    state: &mut MountedUiInstance,
    node: u32,
    motion: &mut Motion,
    now: f64,
    moved: &mut Vec<(u32, [f32; 2])>,
) -> bool {
    let Some(area) = area(state.scroll_view(), node) else {
        return false;
    };
    if area.offset != motion.wrote {
        return false;
    }
    let elapsed = now - motion.start;
    let wanted = AXES.map(|axis| match motion.curves[axis] {
        Some(curve) => motion.from[axis] + curve.covered(elapsed),
        None => area.offset[axis],
    });
    put(state, node, wanted, moved);
    motion.wrote = state
        .view()
        .live_node(node)
        .map_or(motion.wrote, |live| live.state().scroll_offset);
    let blocked = AXES
        .iter()
        .all(|&axis| motion.curves[axis].is_none() || motion.wrote[axis] != wanted[axis]);
    now < motion.end() && !blocked
}

/// Whether a box on `state` is still gliding or flung at `now`.
pub fn moving(state: &MountedUiInstance, now: f64) -> bool {
    state
        .wheel_boxes
        .values()
        .any(|held| held.motion.is_some_and(|motion| now < motion.end()))
}

/// Stop every box holding `from` where its glide or fling has got to, the way
/// a press stops Slint's Flickable.
pub fn stop(state: &mut MountedUiInstance, from: u32) {
    for node in boxes(state, from) {
        if let Some(held) = state.wheel_boxes.get_mut(&node) {
            held.motion = None;
            held.recent.clear();
        }
    }
}

/// Hand one wheel report to what it landed on, and report each box it moved
/// at once: the canvas it is on, the box, and the pixels it took. A glide it
/// starts moves nothing yet: [`tick`] carries it from the next frame on.
///
/// `reach` is what the report landed on, first, and then, outwards, the
/// element each host the canvas is mounted through holds it at. `bar` is the
/// axis of the first one's bar when the report landed on that bar rather than
/// inside its box. `swapped` is the report as a box reads it, with Shift
/// turning it across; a bar reads `turn` as it came. `now` is the frame's time
/// in seconds.
pub fn turn(
    store: &mut UiDocumentStore,
    reach: &[Reach],
    bar: Option<usize>,
    turn: WheelTurn,
    swapped: [f32; 2],
    now: f64,
) -> Vec<(Entity, u32, [f32; 2])> {
    let mut moved = Vec::new();
    let Some(&landed) = reach.first() else {
        return moved;
    };
    let opens = turn.phase == WindowWheelPhase::Started && swapped != [0.0, 0.0];
    let phase = if opens { WindowWheelPhase::Cancelled } else { turn.phase };
    let report = move |at: Reach, travel: [f32; 2]| Report {
        phase,
        travel,
        position: at.position,
        now,
    };
    // Every box the report may go to, innermost first, each with where the
    // pointer is on its own canvas.
    let path: Vec<Reach> = reach
        .iter()
        .flat_map(|at| {
            let nodes = store.get(at.canvas).map(|state| boxes(state, at.node));
            nodes.into_iter().flatten().map(move |node| Reach { node, ..*at })
        })
        .collect();
    // Boxes are asked outermost first whether they keep the report from the
    // boxes inside them. A bar stands beside its own box rather than inside
    // it, so only the boxes holding that one are asked before the bar is.
    let first = usize::from(bar.is_some()).min(path.len());
    let keeper = (first..path.len()).rev().find(|&index| {
        let at = path[index];
        store
            .get_mut(at.canvas)
            .is_some_and(|state| intercepts(state, at.node, report(at, swapped)))
    });
    if let (None, Some(axis)) = (keeper, bar)
        && turn.travel[axis] != 0.0
    {
        if let Some(state) = store.get_mut(landed.canvas) {
            let mut here = Vec::new();
            jump(state, landed.node, axis, turn.travel[axis], &mut here);
            moved.extend(here.into_iter().map(|(node, took)| (landed.canvas, node, took)));
        }
        return moved;
    }
    let mut travel = swapped;
    for &at in &path[keeper.unwrap_or(0)..] {
        let Some(state) = store.get_mut(at.canvas) else {
            continue;
        };
        let mut here = Vec::new();
        let taken = take(state, at.node, report(at, travel), opens, &mut here);
        moved.extend(here.into_iter().map(|(node, took)| (at.canvas, node, took)));
        if taken {
            break;
        }
        // A box that refused the report lets it carry on only along the axes
        // its `overscroll-behavior` chains.
        let asked = travel;
        let view = state.scroll_view();
        let overflow = view.dom.style(at.node).overflow();
        let scrolls = [overflow.x.scrolls(), overflow.y.scrolls()];
        for axis in AXES {
            if scrolls[axis] && !behavior(view, at.node, axis).chains() {
                travel[axis] = 0.0;
            }
        }
        if asked != [0.0, 0.0] && travel == [0.0, 0.0] {
            break;
        }
    }
    moved
}

/// The boxes that scroll from `from` outwards, `from` itself included.
fn boxes(state: &MountedUiInstance, from: u32) -> Vec<u32> {
    let view = state.view();
    let mut path = Vec::new();
    let mut current = Some(from);
    while let Some(node) = current {
        let overflow = view.style(node).overflow();
        if overflow.x.scrolls() || overflow.y.scrolls() {
            path.push(node);
        }
        current = view.parent(node);
    }
    path
}

/// Whether `node` keeps `report` from the boxes inside it, as Slint's
/// Flickable filters a wheel event on its way down.
fn intercepts(state: &mut MountedUiInstance, node: u32, report: Report) -> bool {
    let Some(area) = area(state.scroll_view(), node) else {
        return false;
    };
    let Some(held) = state.wheel_boxes.get_mut(&node) else {
        return report.phase == WindowWheelPhase::Started;
    };
    match report.phase {
        WindowWheelPhase::Started => true,
        WindowWheelPhase::Ended => held.captured,
        WindowWheelPhase::Moved if held.captured => true,
        WindowWheelPhase::Moved | WindowWheelPhase::Cancelled => {
            if allowed(&area, report.travel) && held.holds(INTERCEPT, report.position, report.now) {
                return true;
            }
            held.latch = None;
            false
        }
    }
}

/// Offer `report` to `node`, and say whether it took it. A box that takes the
/// report a gesture `opens` with holds that gesture.
fn take(
    state: &mut MountedUiInstance,
    node: u32,
    report: Report,
    opens: bool,
    moved: &mut Vec<(u32, [f32; 2])>,
) -> bool {
    let Some(area) = area(state.scroll_view(), node) else {
        return false;
    };
    let mut held = state.wheel_boxes.remove(&node).unwrap_or_default();
    let taken = offer(state, node, &area, &mut held, report, moved);
    if taken && opens {
        held.captured = true;
        held.recent.clear();
        held.latch = Some((report.now, report.position));
    }
    if !held.idle() {
        state.wheel_boxes.insert(node, held);
    }
    taken
}

/// What Slint's Flickable does with one wheel event, with the hold refreshed
/// only by a movement.
fn offer(
    state: &mut MountedUiInstance,
    node: u32,
    area: &ScrollArea,
    held: &mut WheelBox,
    report: Report,
    moved: &mut Vec<(u32, [f32; 2])>,
) -> bool {
    let Report {
        phase,
        travel,
        position,
        now,
    } = report;
    // The offset moves against the travel.
    let mut delta = travel.map(|travel| -travel);
    if phase != WindowWheelPhase::Started && delta != [0.0, 0.0] && !allowed(area, delta) {
        // The report is along an axis this box cannot scroll at all, so the
        // box lets go of the wheel at once. A glide it is in runs on, but a
        // later notch no longer adds to it.
        held.captured = false;
        held.latch = None;
        held.recent.clear();
        if let Some(motion) = held.motion.as_mut() {
            motion.merges = false;
        }
        return false;
    }
    if !held.captured
        && phase == WindowWheelPhase::Moved
        && let Some(motion) = held.motion.filter(|motion| motion.merges)
    {
        for axis in AXES {
            if let Some(curve) = motion.curves[axis] {
                delta[axis] += curve.remaining(now - motion.start);
            }
        }
    }
    let current = area.offset;
    let wanted = area.clamped([current[0] + delta[0], current[1] + delta[1]]);
    let delta = [wanted[0] - current[0], wanted[1] - current[1]];
    let moves = delta != [0.0, 0.0];
    if phase != WindowWheelPhase::Ended {
        // A new report stops whatever the box was doing where it has got to.
        held.motion = None;
    }
    match phase {
        WindowWheelPhase::Cancelled => {
            let snapped = super::snap::snap_offset(
                state.scroll_view(),
                node,
                area,
                wanted,
                super::snap::SnapIntent::Directional { origin: current },
            );
            held.needs_snap = false;
            put(state, node, snapped, moved);
        }
        WindowWheelPhase::Started => {
            held.recent.clear();
            held.captured = true;
            held.latch = Some((now, position));
        }
        WindowWheelPhase::Moved if held.captured => {
            held.sample(now, delta);
            held.needs_snap = super::snap::snap_axes(state.view().style(node)).is_some();
            put(state, node, wanted, moved);
        }
        WindowWheelPhase::Moved => {
            let snapped = super::snap::snap_offset(
                state.scroll_view(),
                node,
                area,
                wanted,
                super::snap::SnapIntent::Directional { origin: current },
            );
            let glide_delta = [snapped[0] - current[0], snapped[1] - current[1]];
            let curves = glide_delta.map(|distance| (distance != 0.0).then_some(AxisMotion::glide(distance)));
            held.motion = Motion::new(now, current, curves, true, false);
            held.needs_snap = false;
        }
        WindowWheelPhase::Ended => {
            if held.captured {
                fling(state, node, area, held, current, now);
            }
            held.captured = false;
            if held.motion.is_none() && held.needs_snap {
                held.needs_snap = false;
                let snapped = super::snap::snap_offset(
                    state.scroll_view(),
                    node,
                    area,
                    current,
                    super::snap::SnapIntent::ReSnap,
                );
                if snapped != current {
                    put(state, node, snapped, moved);
                }
            }
            return held.holds(HOLD, position, now);
        }
    }
    if moves && phase != WindowWheelPhase::Started {
        held.latch = Some((now, position));
    }
    if moves || held.holds(HOLD, position, now) {
        return true;
    }
    held.latch = None;
    false
}

/// Fling the box from `from` at the speed the gesture last moved, if it was
/// still moving when the fingers lifted, snapping the projected landing spot
/// when `scroll-snap-type` is active.
fn fling(state: &MountedUiInstance, node: u32, area: &ScrollArea, held: &mut WheelBox, from: [f32; 2], now: f64) {
    let Some(&(last, _)) = held.recent.last() else {
        return;
    };
    let velocity = held.velocity();
    if now - last >= FLING_WINDOW || velocity == [0.0, 0.0] {
        return;
    }
    let mut curves = velocity.map(|speed| (speed != 0.0).then_some(AxisMotion::fling(speed)));
    if super::snap::snap_axes(state.view().style(node)).is_some() {
        let projected = AXES.map(|axis| from[axis] + curves[axis].map_or(0.0, |c| c.distance));
        let snapped = super::snap::snap_offset(
            state.scroll_view(),
            node,
            area,
            projected,
            super::snap::SnapIntent::Directional { origin: from },
        );
        for axis in AXES {
            let delta = snapped[axis] - from[axis];
            curves[axis] = if delta.abs() > 0.01 {
                let duration = curves[axis].map_or(GLIDE, |c| c.duration.max(GLIDE));
                Some(AxisMotion {
                    duration,
                    distance: delta,
                })
            } else {
                None
            };
        }
    }
    held.motion = Motion::new(now, from, curves, false, false);
    if held.motion.is_some() {
        held.needs_snap = false;
    }
}

/// Whether the box has any room at all along an axis `delta` moves on.
fn allowed(area: &ScrollArea, delta: [f32; 2]) -> bool {
    let limit = area.limit();
    AXES.iter().any(|&axis| delta[axis] != 0.0 && limit[axis] > 0.0)
}

/// Move `node` along `axis` by what a wheel over its bar reported, at once.
fn jump(state: &mut MountedUiInstance, node: u32, axis: usize, travel: f32, moved: &mut Vec<(u32, [f32; 2])>) {
    let Some(area) = area(state.scroll_view(), node) else {
        return;
    };
    if let Some(held) = state.wheel_boxes.get_mut(&node) {
        held.motion = None;
        held.needs_snap = false;
    }
    let mut wanted = area.offset;
    wanted[axis] -= travel;
    let snapped = super::snap::snap_offset(
        state.scroll_view(),
        node,
        &area,
        wanted,
        super::snap::SnapIntent::Directional { origin: area.offset },
    );
    put(state, node, snapped, moved);
}

fn put(state: &mut MountedUiInstance, node: u32, wanted: [f32; 2], moved: &mut Vec<(u32, [f32; 2])>) {
    if let Some(took) = scroll_to(state, node, wanted) {
        moved.push((node, took));
    }
}
