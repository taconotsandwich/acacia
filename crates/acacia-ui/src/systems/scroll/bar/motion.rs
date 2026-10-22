//! How a bar gets to the look its state asks for.
//!
//! A box whose `scrollbar-transition` names a part of its bar eases that part
//! to each new look rather than jumping to it, the way an animated binding
//! does: a change of target starts again from wherever the part is drawn at
//! that moment, waits out its delay, then eases over its duration. A bar seen
//! for the first time, or shown again after it was gone, is drawn at once at
//! the look it is in.
//!
//! What a bar is drawn at is stepped once a frame, after layout and input have
//! said what each bar is headed for, and the frame that steps it says when the
//! next frame is wanted: at once while any part moves, at the end of a delay
//! while one only waits, and never while nothing does.

use acacia_ui_layout::DirtyFlags;
use acacia_ui_style::animation::ease;
use acacia_ui_style::{ScrollbarMotion, ScrollbarTransition};

use crate::mounted::MountedUiInstance;

/// How one button of a bar is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Icon {
    /// Its linear fill.
    pub(crate) color: [f32; 4],
    /// How wide and how tall its shape is drawn.
    pub(crate) size: [f32; 2],
}

/// Everything about one bar that may ease.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Pose {
    /// How thick the thumb is, across the bar.
    pub(crate) breadth: f32,
    /// How long the thumb is, along the bar.
    pub(crate) length: f32,
    /// Its two buttons, start then end.
    pub(crate) icons: [Icon; 2],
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
    motion: Option<ScrollbarMotion>,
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
    fn retarget(&mut self, to: T, motion: Option<ScrollbarMotion>, now: f64) {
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
            .mix(self.to, ease(motion.timing, elapsed / motion.duration))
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
            icons: pose.icons.map(|icon| IconMotion {
                color: Tween::at(icon.color),
                width: Tween::at(icon.size[0]),
                height: Tween::at(icon.size[1]),
            }),
        }
    }

    /// The look the bar is drawn at.
    pub(crate) fn shown(&self) -> Pose {
        let now = self.at;
        Pose {
            breadth: self.breadth.value(now),
            length: self.length.value(now),
            icons: self.icons.map(|icon| Icon {
                color: icon.color.value(now),
                size: [icon.width.value(now), icon.height.value(now)],
            }),
        }
    }

    /// Head for `target` as `transition` says, and step to `now`. Says whether
    /// the bar is drawn differently than it was, and how long after `now` it
    /// next moves.
    fn advance(
        &mut self,
        target: Pose,
        transition: &ScrollbarTransition,
        now: f64,
    ) -> (bool, Option<f64>) {
        let before = self.shown();
        self.breadth
            .retarget(target.breadth, transition.thumb_size, now);
        self.length
            .retarget(target.length, transition.thumb_length, now);
        for (motion, icon) in self.icons.iter_mut().zip(target.icons) {
            motion
                .color
                .retarget(icon.color, transition.button_color, now);
            motion
                .width
                .retarget(icon.size[0], transition.button_width, now);
            motion
                .height
                .retarget(icon.size[1], transition.button_height, now);
        }
        self.at = now;
        let due = [self.breadth.due(now), self.length.due(now)]
            .into_iter()
            .chain(self.icons.iter().flat_map(|icon| {
                [
                    icon.color.due(now),
                    icon.width.due(now),
                    icon.height.due(now),
                ]
            }))
            .flatten()
            .reduce(f64::min);
        (self.shown() != before, due)
    }
}

/// Step every bar on `state` that eases to `now`, repainting each box whose bar
/// is drawn differently, and say how long after `now` the next one moves.
pub(crate) fn step(state: &mut MountedUiInstance, now: f64) -> Option<f64> {
    let mut due: Option<f64> = None;
    for node in 0..state.nodes.len() {
        let transition = state.nodes[node].computed_style.scrollbar.transition;
        let eases = transition != ScrollbarTransition::default();
        if !eases && state.nodes[node].scrollbar_motion.is_none() {
            continue;
        }
        let targets = if eases {
            super::targets(state.scroll_view(), node as u32)
        } else {
            [None; 2]
        };
        let mounted = &mut state.nodes[node];
        let motions = mounted.scrollbar_motion.get_or_insert_with(Box::default);
        let mut changed = false;
        for (slot, target) in motions.iter_mut().zip(targets) {
            let Some(target) = target else {
                changed |= slot.take().is_some();
                continue;
            };
            match slot {
                Some(motion) => {
                    let (moved, next) = motion.advance(target, &transition, now);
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
