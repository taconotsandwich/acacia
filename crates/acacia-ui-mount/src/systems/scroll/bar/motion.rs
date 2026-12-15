//! How a bar gets to the look its state asks for.
//!
//! A bar whose part pseudo-element declares a CSS `transition` eases that part
//! to each new look rather than jumping to it: a change of target starts again
//! from wherever the part is drawn at that moment, waits out its delay, then
//! eases over its duration. A bar seen for the first time, or shown again after
//! it was gone, is drawn at once at the look it is in.

use acacia_curve::Ease;
use acacia_ui_layout::DirtyFlags;
use acacia_ui_style::{ComputedStyle, PseudoElement, PseudoState, declares_movement, longhand_id, transition_for};

use crate::mounted::MountedUIInstance;

/// How one value moves to a new target over `duration` seconds after `delay`
/// seconds, paced by `timing`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Motion {
    duration: f32,
    delay: f32,
    timing: Ease,
}

/// Transition timings for one button icon (`color`, `background-color`, `width`, `height`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct IconTransitions {
    pub color: Option<Motion>,
    pub bg_color: Option<Motion>,
    pub width: Option<Motion>,
    pub height: Option<Motion>,
}

/// Transition timings read from scrollbar part styles for one axis.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct PoseTransitions {
    pub breadth: Option<Motion>,
    pub length: Option<Motion>,
    pub thumb_color: Option<Motion>,
    pub track_color: Option<Motion>,
    pub bar_color: Option<Motion>,
    pub buttons: [IconTransitions; 2],
}

/// The first movement transition declared on `style` matching any property in `names`.
pub(crate) fn part_motion(style: Option<&ComputedStyle>, names: &[&str]) -> Option<Motion> {
    let style = style?;
    for name in names {
        let Some(id) = longhand_id(name) else { continue };
        if let Some(t) = transition_for(style, id).filter(|t| t.is_movement()) {
            return Some(Motion {
                duration: t.duration_secs,
                delay: t.delay_secs,
                timing: t.timing_function,
            });
        }
    }
    None
}

/// How one button of a bar is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Icon {
    /// Its glyph linear fill.
    pub color: [f32; 4],
    /// Its optional background linear fill.
    pub bg_color: [f32; 4],
    /// How wide and how tall its glyph is drawn.
    pub size: [f32; 2],
}

/// Everything about one bar that may ease.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    /// How thick the thumb is, across the bar.
    pub(crate) breadth: f32,
    /// How long the thumb is, along the bar.
    pub length: f32,
    /// Thumb fill colour.
    pub(crate) thumb_color: [f32; 4],
    /// Track fill colour.
    pub(crate) track_color: [f32; 4],
    /// Bar strip fill colour.
    pub(crate) bar_color: [f32; 4],
    /// Its two buttons, start then end.
    pub icons: [Icon; 2],
}

/// A value an easing can carry part of the way to another.
trait Mix: Copy + PartialEq {
    fn mix(self, to: Self, progress: f32) -> Self;
}

impl Mix for f32 {
    fn mix(self, to: Self, progress: f32) -> Self {
        self + (to - self) * progress
    }
}

impl Mix for [f32; 4] {
    fn mix(self, to: Self, progress: f32) -> Self {
        std::array::from_fn(|channel| self[channel].mix(to[channel], progress))
    }
}

/// One part's way from where it was drawn when its target last changed to
/// that target.
#[derive(Clone, Copy, Debug)]
struct Tween<T> {
    from: T,
    to: T,
    /// When the target last changed, in seconds on the frame clock.
    start: f64,
    /// How it gets there, or `None` where it jumps.
    motion: Option<Motion>,
}

impl<T: Mix> Tween<T> {
    /// A part resting at `value`.
    fn at(value: T) -> Self {
        Self {
            from: value,
            to: value,
            start: 0.0,
            motion: None,
        }
    }

    /// Head for `to` as `motion` says from `now`, starting from wherever the
    /// part is drawn at `now` when the target is a new one.
    fn retarget(&mut self, to: T, motion: Option<Motion>, now: f64) {
        if to != self.to {
            self.from = self.value(now);
            self.to = to;
            self.start = now;
        }
        self.motion = motion;
    }

    /// Where the part is drawn at `now`.
    fn value(&self, now: f64) -> T {
        let Some(motion) = self.motion else {
            return self.to;
        };
        let elapsed = (now - self.start) as f32 - motion.delay;
        if elapsed >= motion.duration {
            return self.to;
        }
        if elapsed <= 0.0 {
            return self.from;
        }
        self.from
            .mix(self.to, motion.timing.evaluate(elapsed / motion.duration))
    }

    /// How long after `now` the part next moves: zero while it is moving, the
    /// rest of its delay while it waits, and `None` once it has arrived.
    fn due(&self, now: f64) -> Option<f64> {
        let motion = self.motion?;
        if self.from == self.to {
            return None;
        }
        let begins = self.start + f64::from(motion.delay);
        if now >= begins + f64::from(motion.duration) {
            return None;
        }
        Some((begins - now).max(0.0))
    }
}

/// One button's way to how it is drawn.
#[derive(Clone, Copy, Debug)]
struct IconMotion {
    color: Tween<[f32; 4]>,
    bg_color: Tween<[f32; 4]>,
    width: Tween<f32>,
    height: Tween<f32>,
}

/// One bar's way to the look its state asks for.
#[derive(Clone, Copy, Debug)]
pub(crate) struct BarMotion {
    /// When the bar was last stepped, which is the moment it is drawn at.
    at: f64,
    breadth: Tween<f32>,
    length: Tween<f32>,
    thumb_color: Tween<[f32; 4]>,
    track_color: Tween<[f32; 4]>,
    bar_color: Tween<[f32; 4]>,
    icons: [IconMotion; 2],
}

/// Where each of one box's bars has got to, by axis.
pub(crate) type BarMotions = [Option<BarMotion>; 2];

impl BarMotion {
    /// A bar drawn at `pose` from `now`.
    fn at(pose: Pose, now: f64) -> Self {
        Self {
            at: now,
            breadth: Tween::at(pose.breadth),
            length: Tween::at(pose.length),
            thumb_color: Tween::at(pose.thumb_color),
            track_color: Tween::at(pose.track_color),
            bar_color: Tween::at(pose.bar_color),
            icons: pose.icons.map(|icon| IconMotion {
                color: Tween::at(icon.color),
                bg_color: Tween::at(icon.bg_color),
                width: Tween::at(icon.size[0]),
                height: Tween::at(icon.size[1]),
            }),
        }
    }

    /// The look the bar is drawn at.
    pub fn shown(&self) -> Pose {
        let now = self.at;
        Pose {
            breadth: self.breadth.value(now),
            length: self.length.value(now),
            thumb_color: self.thumb_color.value(now),
            track_color: self.track_color.value(now),
            bar_color: self.bar_color.value(now),
            icons: self.icons.map(|icon| Icon {
                color: icon.color.value(now),
                bg_color: icon.bg_color.value(now),
                size: [icon.width.value(now), icon.height.value(now)],
            }),
        }
    }

    /// Head for `target` as `transitions` says, and step to `now`. Says whether
    /// the bar is drawn differently than it was, and how long after `now` it
    /// next moves.
    fn advance(&mut self, target: Pose, transitions: &PoseTransitions, now: f64) -> (bool, Option<f64>) {
        let before = self.shown();
        self.breadth.retarget(target.breadth, transitions.breadth, now);
        self.length.retarget(target.length, transitions.length, now);
        self.thumb_color
            .retarget(target.thumb_color, transitions.thumb_color, now);
        self.track_color
            .retarget(target.track_color, transitions.track_color, now);
        self.bar_color.retarget(target.bar_color, transitions.bar_color, now);
        for ((motion, icon), t) in self.icons.iter_mut().zip(target.icons).zip(transitions.buttons) {
            motion.color.retarget(icon.color, t.color, now);
            motion.bg_color.retarget(icon.bg_color, t.bg_color, now);
            motion.width.retarget(icon.size[0], t.width, now);
            motion.height.retarget(icon.size[1], t.height, now);
        }
        self.at = now;
        let due = [
            self.breadth.due(now),
            self.length.due(now),
            self.thumb_color.due(now),
            self.track_color.due(now),
            self.bar_color.due(now),
        ]
        .into_iter()
        .chain(self.icons.iter().flat_map(|icon| {
            [
                icon.color.due(now),
                icon.bg_color.due(now),
                icon.width.due(now),
                icon.height.due(now),
            ]
        }))
        .flatten()
        .reduce(f64::min);
        (self.shown() != before, due)
    }
}

const SCROLLBAR_SLOTS: [PseudoElement; 4] = [
    PseudoElement::Scrollbar,
    PseudoElement::ScrollbarTrack,
    PseudoElement::ScrollbarThumb,
    PseudoElement::ScrollbarButton,
];

fn node_scrollbar_eases(state: &MountedUIInstance, node: u32) -> bool {
    SCROLLBAR_SLOTS.into_iter().any(|slot| {
        state
            .parts
            .get_in_state(node, slot, PseudoState::empty())
            .is_some_and(declares_movement)
            || state.parts.get(node, slot).is_some_and(declares_movement)
    })
}

/// Step every bar on `state` that eases to `now`, repainting each box whose bar
/// is drawn differently, and say how long after `now` the next one moves.
pub fn step(state: &mut MountedUIInstance, now: f64) -> Option<f64> {
    let mut due: Option<f64> = None;
    let mut cursor = 0u32;
    while let Some(idx) = state.next_live_index(cursor) {
        cursor = idx + 1;
        let eases = node_scrollbar_eases(state, idx);
        if !eases
            && state
                .view()
                .live_node(idx)
                .is_none_or(|live| live.state().scrollbar_motion.is_none())
        {
            continue;
        }
        let targets = if eases {
            super::targets(state.scroll_view(), idx)
        } else {
            [None; 2]
        };
        let Some(mut live) = state.live_node_mut(idx) else {
            continue;
        };
        let mounted = live.state_mut();
        let motions = mounted.scrollbar_motion.get_or_insert_with(Box::default);
        let mut changed = false;
        for (slot, target) in motions.iter_mut().zip(targets) {
            let Some((target, transitions)) = target else {
                changed |= slot.take().is_some();
                continue;
            };
            match slot {
                Some(motion) => {
                    let (moved, next) = motion.advance(target, &transitions, now);
                    changed |= moved;
                    due = match (due, next) {
                        (Some(due), Some(next)) => Some(due.min(next)),
                        (due, next) => due.or(next),
                    };
                }
                None => *slot = Some(BarMotion::at(target, now)),
            }
        }
        if motions.iter().all(Option::is_none) {
            mounted.scrollbar_motion = None;
        }
        if changed {
            mounted.dirty.insert(DirtyFlags::PAINT_DIRTY);
        }
    }
    due
}
