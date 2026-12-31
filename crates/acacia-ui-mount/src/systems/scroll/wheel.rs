//! What a wheel does to the boxes it turns over, with glide, fling, and smooth
//! scroll motion driven by `UIMotionPort` (backed by `acacia-tween`).
//!
//! Every report arrives with the phase of the gesture that sent it. A wheel
//! that clicks through notches reports each notch as `Moved` with no gesture
//! open, and the box glides the notch's distance over [`GLIDE`], slowing evenly
//! to rest; a notch that arrives mid-glide adds what the glide had left. A
//! trackpad opens a gesture with `Started`: the box it lands on holds it,
//! follows each `Moved` as it comes, and flings on `Ended` at the speed the
//! fingers last moved, slowing by [`DECELERATION`] until it rests or reaches
//! its end. `Cancelled`, which is what a host that knows no phases sends, puts
//! the box there at once. A `Started` that already moves opens and holds the
//! gesture.
//!
//! Which box takes a report is decided by [`INTERCEPT`] and [`HOLD`] windows.
//! `overscroll-behavior` still decides whether a report a box refused carries
//! on to the boxes holding it.
//!
//! A touch pan that lifts while it drags flings its box on the same curve
//! ([`touch`]), and a box that moved says once when it comes to rest
//! ([`rest`]).

use std::collections::BTreeMap;

use acacia_core::Entity;
use acacia_curve::Ease;
use acacia_ecs::World;
use acacia_ui_api::motion::{UIMotionHost, UIMotionPort, UIScrollAxisCurve, UIScrollMotion};
use acacia_window::WindowWheelPhase;

use crate::components::UILayoutState;
use crate::ecs_dom::UIWorldViews;
use crate::mounted::{MountedUIInstance, UIDocumentStore};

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

/// Queued scroll motion command waiting to be flushed into `UIMotionPort`.
#[derive(Clone, Copy, Debug)]
pub(crate) enum PendingScrollMotion {
    Start {
        node: Entity,
        motion: UIScrollMotion,
        /// Target offset to jump to immediately if no `UIMotionPort` is installed.
        jump_if_no_host: Option<[f32; 2]>,
    },
    Stop {
        node: Entity,
    },
}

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
    pub node: Entity,
    pub position: [f32; 2],
}

/// What the boxes on one canvas remember between wheel reports, by node.
pub(crate) type WheelBoxes = BTreeMap<Entity, WheelBox>;

/// What one box remembers between wheel reports and touch pans.
#[derive(Clone, Debug, Default)]
pub(crate) struct WheelBox {
    /// Whether the box holds a trackpad gesture until the fingers lift.
    captured: bool,
    /// Whether the box holds a touch pan that moved it until its finger lifts.
    panned: bool,
    /// When and where the box last took the wheel.
    latch: Option<(f64, [f32; 2])>,
    /// The gesture's latest movements, oldest first: when each arrived and
    /// how far it moved the offset.
    recent: Vec<(f64, [f32; 2])>,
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

fn motion_host(world: &World) -> Option<&'static dyn UIMotionHost> {
    world.resources().borrow::<UIMotionPort>().map(|port| port.host())
}

fn glide_curve(distance: f32) -> UIScrollAxisCurve {
    UIScrollAxisCurve::new(GLIDE, distance, Ease::OutQuad)
}

fn smooth_curve(distance: f32) -> UIScrollAxisCurve {
    UIScrollAxisCurve::new(SMOOTH_DURATION, distance, Ease::OutQuad)
}

fn fling_curve(velocity: f32) -> UIScrollAxisCurve {
    let duration = f64::from(velocity.abs() / DECELERATION);
    UIScrollAxisCurve::new(duration, 0.5 * velocity * duration as f32, Ease::OutQuad)
}

/// Flush any queued scroll motion commands on `state` into `UIMotionPort`,
/// falling back to immediate `scroll_to` when no motion host is installed.
pub fn flush_pending(world: &mut World, canvas: Entity, state: &mut MountedUIInstance) -> Vec<(Entity, [f32; 2])> {
    let mut moved = Vec::new();
    if state.pending_scroll_motions.is_empty() {
        return moved;
    }
    let host = motion_host(world);
    let clock = state.clock;
    let commands = std::mem::take(&mut state.pending_scroll_motions);
    for command in commands {
        match command {
            PendingScrollMotion::Start {
                node,
                motion,
                jump_if_no_host,
            } => {
                if let Some(host) = host {
                    host.start_scroll_motion(world, canvas, clock, node, motion);
                } else if let Some(target) = jump_if_no_host {
                    put(world, state, node, target, &mut moved);
                }
            }
            PendingScrollMotion::Stop { node } => {
                if let Some(host) = host {
                    host.stop_scroll_motion(world, canvas, node);
                }
            }
        }
    }
    moved
}

pub(crate) fn has_motion(world: &World, canvas: Entity, state: &MountedUIInstance, node: Entity) -> bool {
    for command in state.pending_scroll_motions.iter().rev() {
        match *command {
            PendingScrollMotion::Start { node: n, .. } if n == node => return true,
            PendingScrollMotion::Stop { node: n } if n == node => return false,
            _ => {}
        }
    }
    motion_host(world).is_some_and(|host| host.scroll_motion(world, canvas, node).is_some())
}

fn queue_start(state: &mut MountedUIInstance, node: Entity, motion: UIScrollMotion, jump_if_no_host: Option<[f32; 2]>) {
    state.pending_scroll_motions.push(PendingScrollMotion::Start {
        node,
        motion,
        jump_if_no_host,
    });
}

fn queue_stop(state: &mut MountedUIInstance, node: Entity) {
    state.pending_scroll_motions.push(PendingScrollMotion::Stop { node });
}

/// Carry every gliding or flung box on `state` to where its tween track has
/// reached at `now`, and report the pixels each moved by.
pub fn tick(world: &mut World, canvas: Entity, state: &mut MountedUIInstance, now: f64) -> Vec<(Entity, [f32; 2])> {
    let mut moved = flush_pending(world, canvas, state);
    tick_matching(world, canvas, state, now, false, &mut moved);
    moved
}

/// Step active CSS `scroll-behavior: smooth` tween tracks during `ui_motion_frame_system`.
pub(crate) fn tick_smooth(
    world: &mut World,
    canvas: Entity,
    state: &mut MountedUIInstance,
    now: f64,
) -> Vec<(Entity, [f32; 2])> {
    let mut moved = flush_pending(world, canvas, state);
    tick_matching(world, canvas, state, now, true, &mut moved);
    moved
}

fn tick_matching(
    world: &mut World,
    canvas: Entity,
    state: &mut MountedUIInstance,
    now: f64,
    only_smooth: bool,
    moved: &mut Vec<(Entity, [f32; 2])>,
) {
    if let Some(host) = motion_host(world) {
        let mut running = Vec::new();
        host.collect_scroll_motions(world, canvas, only_smooth, &mut running);
        for (node, motion) in running {
            let goes_on = advance(world, state, node, &motion, now, moved);
            if goes_on {
                let wrote = world
                    .get::<UILayoutState>(node)
                    .map_or(motion.wrote, |layout| layout.scroll_offset());
                host.set_scroll_motion_wrote(world, canvas, node, wrote);
            } else {
                host.stop_scroll_motion(world, canvas, node);
            }
        }
    }
    state.wheel_boxes.retain(|_, held| {
        held.latch = held.latch.filter(|(when, _)| now - when < INTERCEPT);
        !held.idle()
    });
}

/// Mark `node` as needing scroll-snap settlement once any active drag/pan ends.
pub(crate) fn mark_needs_snap(world: &World, state: &mut MountedUIInstance, node: Entity) {
    if super::snap::snap_axes(&state.style(world, node)).is_some() {
        state.wheel_boxes.entry(node).or_default().needs_snap = true;
    }
}

/// Queue a CSS `scroll-behavior: smooth` tween on `node` from `from` to `wanted`.
pub(crate) fn start_smooth(state: &mut MountedUIInstance, node: Entity, from: [f32; 2], wanted: [f32; 2]) {
    let curves = AXES.map(|axis| {
        let distance = wanted[axis] - from[axis];
        (distance.abs() > 0.01).then_some(smooth_curve(distance))
    });
    let now = state.scroll_clock_secs;
    if let Some(motion) = UIScrollMotion::new(now, from, curves, false, true) {
        queue_start(state, node, motion, Some(wanted));
        let held = state.wheel_boxes.entry(node).or_default();
        held.needs_snap = false;
        held.unsettled = true;
    }
}

/// Snap any box whose drag/pan/trackpad gesture has ended and is no longer held.
pub(crate) fn snap_idle(world: &mut World, canvas: Entity, state: &mut MountedUIInstance) -> Vec<(Entity, [f32; 2])> {
    let grabbed = state.scrollbar_grab.map(|grab| grab.node);
    let pending: Vec<Entity> = state
        .wheel_boxes
        .iter()
        .filter_map(|(&node, held)| {
            let holding =
                held.captured || held.panned || has_motion(world, canvas, state, node) || grabbed == Some(node);
            (!holding && held.needs_snap).then_some(node)
        })
        .collect();
    let mut moved = Vec::new();
    for node in pending {
        if let Some(held) = state.wheel_boxes.get_mut(&node) {
            held.needs_snap = false;
        }
        let Some((area, snapped, smooth)) = ({
            let views = UIWorldViews::new(world);
            let view = state.scroll_view(&views);
            area(view, node).map(|area| {
                let snapped = super::snap::snap_offset(view, node, &area, area.offset, super::snap::SnapIntent::ReSnap);
                let smooth = view.dom.style(node).scroll_behavior == acacia_ui_style::ScrollBehavior::Smooth;
                (area, snapped, smooth)
            })
        }) else {
            continue;
        };
        if snapped != area.offset {
            if smooth {
                start_smooth(state, node, area.offset, snapped);
            } else {
                put(world, state, node, snapped, &mut moved);
            }
        }
    }
    moved.extend(flush_pending(world, canvas, state));
    moved
}

/// Put `node` where `motion` has reached at `now`, and say whether the motion
/// goes on.
fn advance(
    world: &mut World,
    state: &mut MountedUIInstance,
    node: Entity,
    motion: &UIScrollMotion,
    now: f64,
    moved: &mut Vec<(Entity, [f32; 2])>,
) -> bool {
    let Some(area) = ({
        let views = UIWorldViews::new(world);
        area(state.scroll_view(&views), node)
    }) else {
        return false;
    };
    if area.offset != motion.wrote {
        return false;
    }
    let wanted = motion.sample(now, area.offset);
    put(world, state, node, wanted, moved);
    let wrote = world
        .get::<UILayoutState>(node)
        .map_or(motion.wrote, |layout| layout.scroll_offset());
    let blocked = AXES
        .iter()
        .all(|&axis| motion.curves[axis].is_none() || wrote[axis] != wanted[axis]);
    now < motion.end() && !blocked
}

/// Whether a box on `state` is still gliding, flung, or smoothing at `now`.
pub fn moving(world: &World, canvas: Entity, state: &MountedUIInstance, now: f64) -> bool {
    if state.pending_scroll_motions.iter().any(|command| match *command {
        PendingScrollMotion::Start { motion, .. } => now < motion.end(),
        PendingScrollMotion::Stop { .. } => false,
    }) {
        return true;
    }
    motion_host(world).is_some_and(|host| host.has_moving_scroll_tracks(world, canvas, now))
}

/// Stop every box holding `from` where its glide, fling, or smooth scroll has
/// got to.
pub fn stop(world: &mut World, canvas: Entity, state: &mut MountedUIInstance, from: Entity) {
    let nodes = boxes(world, state, from);
    for node in nodes {
        queue_stop(state, node);
        if let Some(held) = state.wheel_boxes.get_mut(&node) {
            held.recent.clear();
        }
    }
    let _ = flush_pending(world, canvas, state);
}

/// Hand one wheel report to what it landed on, and report each box it moved
/// at once: the canvas it is on, the box, and the pixels it took. A glide it
/// starts moves nothing yet when `UIMotionPort` is installed: [`tick`] carries
/// it from the next frame on.
pub fn turn(
    world: &mut World,
    reach: &[Reach],
    bar: Option<usize>,
    turn: WheelTurn,
    swapped: [f32; 2],
    now: f64,
) -> Vec<(Entity, Entity, [f32; 2])> {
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
    let path: Vec<Reach> = {
        let Some(store) = world.get_resource::<UIDocumentStore>() else {
            return moved;
        };
        reach
            .iter()
            .flat_map(|at| {
                let nodes = store.get(at.canvas).map(|state| boxes(world, state, at.node));
                nodes.into_iter().flatten().map(move |node| Reach { node, ..*at })
            })
            .collect()
    };
    let first = usize::from(bar.is_some()).min(path.len());
    let keeper = (first..path.len()).rev().find(|&index| {
        let at = path[index];
        UIDocumentStore::with_instance_mut(world, at.canvas, |world, state| {
            intercepts(world, state, at.node, report(at, swapped))
        })
        .unwrap_or(false)
    });
    if let (None, Some(axis)) = (keeper, bar)
        && turn.travel[axis] != 0.0
    {
        UIDocumentStore::with_instance_mut(world, landed.canvas, |world, state| {
            let mut here = Vec::new();
            jump(
                world,
                landed.canvas,
                state,
                landed.node,
                axis,
                turn.travel[axis],
                &mut here,
            );
            moved.extend(here.into_iter().map(|(node, took)| (landed.canvas, node, took)));
        });
        return moved;
    }
    let mut travel = swapped;
    for &at in &path[keeper.unwrap_or(0)..] {
        let mut stop_here = false;
        UIDocumentStore::with_instance_mut(world, at.canvas, |world, state| {
            let mut here = Vec::new();
            let taken = take(world, at.canvas, at.node, state, report(at, travel), opens, &mut here);
            moved.extend(here.into_iter().map(|(node, took)| (at.canvas, node, took)));
            if taken {
                stop_here = true;
                return;
            }
            let asked = travel;
            let views = UIWorldViews::new(world);
            let view = state.scroll_view(&views);
            let overflow = view.dom.style(at.node).overflow();
            let scrolls = [overflow.x.scrolls(), overflow.y.scrolls()];
            for axis in AXES {
                if scrolls[axis] && !behavior(view, at.node, axis).chains() {
                    travel[axis] = 0.0;
                }
            }
            if asked != [0.0, 0.0] && travel == [0.0, 0.0] {
                stop_here = true;
            }
        });
        if stop_here {
            break;
        }
    }
    moved
}

/// The boxes that scroll from `from` outwards, `from` itself included.
fn boxes(world: &World, state: &MountedUIInstance, from: Entity) -> Vec<Entity> {
    let views = UIWorldViews::new(world);
    let view = views.tree(state);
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

fn intercepts(world: &World, state: &mut MountedUIInstance, node: Entity, report: Report) -> bool {
    let Some(area) = ({
        let views = UIWorldViews::new(world);
        area(state.scroll_view(&views), node)
    }) else {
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

fn take(
    world: &mut World,
    canvas: Entity,
    node: Entity,
    state: &mut MountedUIInstance,
    report: Report,
    opens: bool,
    moved: &mut Vec<(Entity, [f32; 2])>,
) -> bool {
    let Some(area) = ({
        let views = UIWorldViews::new(world);
        area(state.scroll_view(&views), node)
    }) else {
        return false;
    };
    let mut held = state.wheel_boxes.remove(&node).unwrap_or_default();
    let taken = offer(world, canvas, node, state, &area, &mut held, report, moved);
    if taken && opens {
        held.captured = true;
        held.recent.clear();
        held.latch = Some((report.now, report.position));
    }
    if !held.idle() {
        state.wheel_boxes.insert(node, held);
    }
    moved.extend(flush_pending(world, canvas, state));
    taken
}

#[allow(clippy::too_many_arguments)]
fn offer(
    world: &mut World,
    canvas: Entity,
    node: Entity,
    state: &mut MountedUIInstance,
    area: &ScrollArea,
    held: &mut WheelBox,
    report: Report,
    moved: &mut Vec<(Entity, [f32; 2])>,
) -> bool {
    let Report {
        phase,
        travel,
        position,
        now,
    } = report;
    let host = motion_host(world);
    let mut delta = travel.map(|travel| -travel);
    if phase != WindowWheelPhase::Started && delta != [0.0, 0.0] && !allowed(area, delta) {
        held.captured = false;
        held.latch = None;
        held.recent.clear();
        if let Some(host) = host {
            host.disable_scroll_motion_merge(world, canvas, node);
        }
        return false;
    }
    if !held.captured
        && phase == WindowWheelPhase::Moved
        && let Some(motion) = host.and_then(|host| host.scroll_motion(world, canvas, node))
        && motion.merges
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
        queue_stop(state, node);
    }
    match phase {
        WindowWheelPhase::Cancelled => {
            let snapped = {
                let views = UIWorldViews::new(world);
                super::snap::snap_offset(
                    state.scroll_view(&views),
                    node,
                    area,
                    wanted,
                    super::snap::SnapIntent::Directional { origin: current },
                )
            };
            held.needs_snap = false;
            put(world, state, node, snapped, moved);
        }
        WindowWheelPhase::Started => {
            held.recent.clear();
            held.captured = true;
            held.latch = Some((now, position));
        }
        WindowWheelPhase::Moved if held.captured => {
            held.sample(now, delta);
            held.needs_snap = super::snap::snap_axes(&state.style(world, node)).is_some();
            put(world, state, node, wanted, moved);
        }
        WindowWheelPhase::Moved => {
            let snapped = {
                let views = UIWorldViews::new(world);
                super::snap::snap_offset(
                    state.scroll_view(&views),
                    node,
                    area,
                    wanted,
                    super::snap::SnapIntent::Directional { origin: current },
                )
            };
            let glide_delta = [snapped[0] - current[0], snapped[1] - current[1]];
            let curves = glide_delta.map(|distance| (distance != 0.0).then_some(glide_curve(distance)));
            if let Some(motion) = UIScrollMotion::new(now, current, curves, true, false) {
                queue_start(state, node, motion, Some(snapped));
            }
            held.needs_snap = false;
        }
        WindowWheelPhase::Ended => {
            let mut started_fling = false;
            if held.captured {
                started_fling = fling(world, state, node, area, held, current, now);
            }
            held.captured = false;
            if !started_fling && held.needs_snap {
                held.needs_snap = false;
                let snapped = {
                    let views = UIWorldViews::new(world);
                    super::snap::snap_offset(
                        state.scroll_view(&views),
                        node,
                        area,
                        current,
                        super::snap::SnapIntent::ReSnap,
                    )
                };
                if snapped != current {
                    put(world, state, node, snapped, moved);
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

/// Queue a fling tween on `node` from `from` at the speed the gesture last
/// moved, snapping the projected landing spot when `scroll-snap-type` is active.
fn fling(
    world: &World,
    state: &mut MountedUIInstance,
    node: Entity,
    area: &ScrollArea,
    held: &mut WheelBox,
    from: [f32; 2],
    now: f64,
) -> bool {
    let Some(&(last, _)) = held.recent.last() else {
        return false;
    };
    let velocity = held.velocity();
    if now - last >= FLING_WINDOW || velocity == [0.0, 0.0] {
        return false;
    }
    let mut curves = velocity.map(|speed| (speed != 0.0).then_some(fling_curve(speed)));
    if super::snap::snap_axes(&state.style(world, node)).is_some() {
        let projected = AXES.map(|axis| from[axis] + curves[axis].map_or(0.0, |c| c.distance));
        let snapped = {
            let views = UIWorldViews::new(world);
            super::snap::snap_offset(
                state.scroll_view(&views),
                node,
                area,
                projected,
                super::snap::SnapIntent::Directional { origin: from },
            )
        };
        for axis in AXES {
            let delta = snapped[axis] - from[axis];
            curves[axis] = if delta.abs() > 0.01 {
                let duration = curves[axis].map_or(GLIDE, |c| c.duration.max(GLIDE));
                Some(UIScrollAxisCurve::new(duration, delta, Ease::OutQuad))
            } else {
                None
            };
        }
    }
    let Some(motion) = UIScrollMotion::new(now, from, curves, false, false) else {
        return false;
    };
    queue_start(state, node, motion, None);
    held.needs_snap = false;
    true
}

fn allowed(area: &ScrollArea, delta: [f32; 2]) -> bool {
    let limit = area.limit();
    AXES.iter().any(|&axis| delta[axis] != 0.0 && limit[axis] > 0.0)
}

fn jump(
    world: &mut World,
    canvas: Entity,
    state: &mut MountedUIInstance,
    node: Entity,
    axis: usize,
    travel: f32,
    moved: &mut Vec<(Entity, [f32; 2])>,
) {
    let Some(snapped) = ({
        let views = UIWorldViews::new(world);
        let view = state.scroll_view(&views);
        area(view, node).map(|area| {
            let mut wanted = area.offset;
            wanted[axis] -= travel;
            super::snap::snap_offset(
                view,
                node,
                &area,
                wanted,
                super::snap::SnapIntent::Directional { origin: area.offset },
            )
        })
    }) else {
        return;
    };
    queue_stop(state, node);
    if let Some(held) = state.wheel_boxes.get_mut(&node) {
        held.needs_snap = false;
    }
    put(world, state, node, snapped, moved);
    let _ = flush_pending(world, canvas, state);
}

fn put(
    world: &mut World,
    state: &mut MountedUIInstance,
    node: Entity,
    wanted: [f32; 2],
    moved: &mut Vec<(Entity, [f32; 2])>,
) {
    if let Some(took) = scroll_to(world, state, node, wanted) {
        moved.push((node, took));
    }
}
