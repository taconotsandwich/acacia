//! Animation and UI property ports bridging UI presentation and the unified
//! tween/animation runtime without cross-package coupling.

use std::sync::Arc;

use acacia_curve::{Ease, ValueCurve};
use acacia_value::Value;

use crate::ids::{UIElementId, UIPropertyId};

/// Schedule set label for UI systems running before late-update tween/track advancement.
pub const UI_PRE_STYLE_SET: &str = "ui_pre_style";
/// Schedule set label for UI style resolution and restyle reconciliation.
pub const UI_STYLE_SET: &str = "ui_style_resolution";
/// Schedule set label for UI layout, shaping, accessibility, and motion frame demand.
pub const UI_POST_STYLE_SET: &str = "ui_post_style";
/// Schedule set label matching `TweenPlugin`'s late-update advancement pass.
pub const TWEEN_LATE_ADVANCE_SET: &str = "acacia_tween_advance";

/// Priority layer for CSS motion writes targeting one `(canvas, element, property)`.
///
/// Higher-discriminant layers override lower ones above the base cascaded style:
/// `CssTransition` overrides `CssAnimation`.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum UIPropertyWriteLayer {
    CssAnimation = 0,
    CssTransition = 1,
}

/// Target UI property driven by CSS transitions or CSS `@keyframes`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum UIAnimTarget {
    /// Canonical UI style longhand.
    Longhand(UIPropertyId),
    /// Custom UI shader material parameter (`material-<name>`).
    MaterialProperty(String),
}

impl UIAnimTarget {
    /// Canonical longhand identifier when this target drives a CSS longhand.
    pub const fn longhand(&self) -> Option<UIPropertyId> {
        match self {
            Self::Longhand(id) => Some(*id),
            Self::MaterialProperty(_) => None,
        }
    }

    /// Custom material parameter name when this target drives `material-<name>`.
    pub fn material_property(&self) -> Option<&str> {
        match self {
            Self::Longhand(_) => None,
            Self::MaterialProperty(name) => Some(name.as_str()),
        }
    }
}

impl From<UIPropertyId> for UIAnimTarget {
    fn from(id: UIPropertyId) -> Self {
        Self::Longhand(id)
    }
}

/// CSS `animation-iteration-count` runtime form carried across the motion port.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UIIterationCount {
    Finite(f32),
    Infinite,
}

impl UIIterationCount {
    /// Numeric iteration count, or `f32::INFINITY` when infinite.
    pub const fn count(self) -> f32 {
        match self {
            Self::Finite(count) => count,
            Self::Infinite => f32::INFINITY,
        }
    }
}

/// CSS `animation-direction` runtime form carried across the motion port.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UIPlaybackDirection {
    Normal,
    Reverse,
    Alternate,
    AlternateReverse,
}

impl UIPlaybackDirection {
    /// Whether `iteration` (0-based) plays backwards.
    pub fn reverses(self, iteration: f32) -> bool {
        let odd = (iteration.max(0.0) as u64) % 2 == 1;
        match self {
            Self::Normal => false,
            Self::Reverse => true,
            Self::Alternate => odd,
            Self::AlternateReverse => !odd,
        }
    }
}

/// CSS `animation-fill-mode` runtime form carried across the motion port.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UIFillMode {
    None,
    Forwards,
    Backwards,
    Both,
}

impl UIFillMode {
    /// Whether the animation applies before its active duration begins.
    pub const fn fills_before(self) -> bool {
        matches!(self, Self::Backwards | Self::Both)
    }

    /// Whether the animation retains its end state after its last run ends.
    pub const fn fills_after(self) -> bool {
        matches!(self, Self::Forwards | Self::Both)
    }
}

/// CSS `animation-play-state` runtime form carried across the motion port.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UIPlayState {
    Running,
    Paused,
}

/// Compiled curve and cascaded baseline for one UI target inside a `@keyframes` track.
#[derive(Clone, Debug, PartialEq)]
pub struct UIPropertyTrackCurve {
    pub target: UIAnimTarget,
    pub curve: ValueCurve,
    pub baseline: Option<Value>,
}

/// Compiled CSS `@keyframes` entry handed from style resolution to the animation runtime.
#[derive(Clone, Debug, PartialEq)]
pub struct UIKeyframeTrackInput {
    pub name: String,
    pub tracks: Arc<[UIPropertyTrackCurve]>,
    pub duration_secs: f32,
    pub delay_secs: f32,
    pub iteration_count: UIIterationCount,
    pub direction: UIPlaybackDirection,
    pub fill: UIFillMode,
    pub play_state: UIPlayState,
    pub timing: Ease,
}

/// One CSS `transition-*` property candidate reported by style resolution.
#[derive(Clone, Debug, PartialEq)]
pub struct UITransitionCandidate {
    pub target: UIAnimTarget,
    /// Property ID carried on transition lifecycle events (`UIEventKey::transition`).
    pub event_property: UIPropertyId,
    pub old_value: Option<Value>,
    pub new_value: Option<Value>,
    pub duration_secs: f32,
    pub delay_secs: f32,
    pub timing: Ease,
}

/// One UI property write produced by a CSS animation or CSS transition pass.
#[derive(Clone, Debug, PartialEq)]
pub struct UICssPropertyWrite {
    pub element: UIElementId,
    pub target: UIAnimTarget,
    /// Cascade layer producing this write (`CssAnimation` vs `CssTransition`).
    pub layer: UIPropertyWriteLayer,
    /// `Some(value)` writes the property; `None` restores the cascaded style
    /// or clears an absent custom material parameter.
    pub value: Option<Value>,
    /// True while the driving animation/transition on this property is still running.
    pub moving: bool,
    /// Whether non-composited UI damage should be marked for this write.
    pub damage: bool,
}

/// One axis of a scroll motion curve (glide, fling, or smooth scroll), in offset pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UIScrollAxisCurve {
    pub duration: f64,
    pub distance: f32,
    pub ease: Ease,
}

impl UIScrollAxisCurve {
    /// Covers `distance` over `duration` seconds using `ease`.
    pub const fn new(duration: f64, distance: f32, ease: Ease) -> Self {
        Self {
            duration,
            distance,
            ease,
        }
    }

    /// How far the motion has carried the offset `elapsed` seconds in.
    pub fn covered(self, elapsed: f64) -> f32 {
        if self.duration <= 0.0 {
            return 0.0;
        }
        let u = (elapsed / self.duration).clamp(0.0, 1.0) as f32;
        self.distance * self.ease.evaluate(u)
    }

    /// How far the motion still has to go `elapsed` seconds in.
    pub fn remaining(self, elapsed: f64) -> f32 {
        self.distance - self.covered(elapsed)
    }
}

/// Active scroll motion track owned by the tween runtime for one `(canvas, node)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UIScrollMotion {
    pub start: f64,
    pub from: [f32; 2],
    pub curves: [Option<UIScrollAxisCurve>; 2],
    /// The offset the motion last wrote. If the container is found elsewhere,
    /// another actor moved it and the motion terminates.
    pub wrote: [f32; 2],
    /// Whether a subsequent wheel notch adds the remaining distance of this motion.
    pub merges: bool,
    /// Whether this motion is a CSS `scroll-behavior: smooth` animation that
    /// ticks during `ui_motion_frame_system` even when input is not routing.
    pub smooth: bool,
}

impl UIScrollMotion {
    /// Build a scroll motion when at least one axis has a curve.
    pub fn new(
        start: f64,
        from: [f32; 2],
        curves: [Option<UIScrollAxisCurve>; 2],
        merges: bool,
        smooth: bool,
    ) -> Option<Self> {
        curves.iter().any(Option::is_some).then_some(Self {
            start,
            from,
            curves,
            wrote: from,
            merges,
            smooth,
        })
    }

    /// When the longest active axis curve comes to rest.
    pub fn end(&self) -> f64 {
        self.curves
            .iter()
            .flatten()
            .map(|curve| self.start + curve.duration)
            .fold(self.start, f64::max)
    }

    /// Target scroll offset at `now`, keeping axes without a curve at `current`.
    pub fn sample(&self, now: f64, current: [f32; 2]) -> [f32; 2] {
        let elapsed = now - self.start;
        [
            match self.curves[0] {
                Some(curve) => self.from[0] + curve.covered(elapsed),
                None => current[0],
            },
            match self.curves[1] {
                Some(curve) => self.from[1] + curve.covered(elapsed),
                None => current[1],
            },
        ]
    }
}

#[cfg(feature = "ecs")]
mod ecs_ports {
    use super::*;
    use crate::action::UIEventKey;
    use acacia_core::{ClockId, Entity};
    use acacia_ecs::{Resource, World};

    /// Backend implemented by the UI mount system to apply CSS motion writes and
    /// emit motion lifecycle events without exposing UI internals to the tween runtime.
    pub trait UIPropertyBackend: Send + Sync + 'static {
        fn is_element_alive(&self, world: &World, canvas: Entity, element: UIElementId) -> bool;

        fn canvas_effective_clock(&self, world: &World, canvas: Entity) -> Option<ClockId>;

        /// Interpolate two animated values according to `target`'s CSS rules.
        fn interpolate_target(&self, target: &UIAnimTarget, from: &Value, to: &Value, progress: f32) -> Value {
            let _ = target;
            acacia_value::interpolate(from, to, progress)
        }

        fn apply_track_writes(
            &self,
            world: &mut World,
            canvas: Entity,
            writes: &[UICssPropertyWrite],
            finalize_composited_nodes: &[UIElementId],
        );

        fn publish_motion_events(&self, world: &mut World, canvas: Entity, events: &[(UIElementId, UIEventKey)]);
    }

    /// World resource registering the active UI property backend.
    #[derive(Clone, Copy)]
    pub struct UIPropertyPort {
        backend: &'static dyn UIPropertyBackend,
    }

    impl UIPropertyPort {
        pub const fn new(backend: &'static dyn UIPropertyBackend) -> Self {
            Self { backend }
        }

        pub fn backend(self) -> &'static dyn UIPropertyBackend {
            self.backend
        }
    }

    impl Resource for UIPropertyPort {}

    /// Host implemented by the animation/tween runtime to reconcile and drive UI CSS
    /// transitions and `@keyframes` tracks.
    pub trait UIMotionHost: Send + Sync + 'static {
        fn collect_canvas_transition_elements(&self, world: &World, canvas: Entity, out: &mut Vec<UIElementId>);

        fn reconcile_element_transitions(
            &self,
            world: &mut World,
            canvas: Entity,
            clock: ClockId,
            element: UIElementId,
            reduced_motion: bool,
            candidates: &[UITransitionCandidate],
        );

        #[allow(clippy::too_many_arguments)]
        fn reconcile_element_animations(
            &self,
            world: &mut World,
            canvas: Entity,
            clock: ClockId,
            element: UIElementId,
            reduced_motion: bool,
            inputs: &[UIKeyframeTrackInput],
        );

        fn flush_restyled_elements(&self, world: &mut World, canvas: Entity, clock: ClockId, elements: &[UIElementId]);

        fn sync_canvas_clock(&self, world: &mut World, canvas: Entity, clock: ClockId);

        fn clear_canvas(&self, world: &mut World, canvas: Entity);

        fn prune_element(&self, world: &mut World, canvas: Entity, element: UIElementId);

        fn has_moving_tracks(&self, world: &World, canvas: Entity) -> bool;

        fn start_scroll_motion(
            &self,
            world: &World,
            canvas: Entity,
            clock: ClockId,
            node: Entity,
            motion: UIScrollMotion,
        ) {
            let _ = (world, canvas, clock, node, motion);
        }

        fn stop_scroll_motion(&self, world: &World, canvas: Entity, node: Entity) {
            let _ = (world, canvas, node);
        }

        fn scroll_motion(&self, world: &World, canvas: Entity, node: Entity) -> Option<UIScrollMotion> {
            let _ = (world, canvas, node);
            None
        }

        fn set_scroll_motion_wrote(&self, world: &World, canvas: Entity, node: Entity, wrote: [f32; 2]) {
            let _ = (world, canvas, node, wrote);
        }

        fn disable_scroll_motion_merge(&self, world: &World, canvas: Entity, node: Entity) {
            let _ = (world, canvas, node);
        }

        fn collect_scroll_motions(
            &self,
            world: &World,
            canvas: Entity,
            only_smooth: bool,
            out: &mut Vec<(Entity, UIScrollMotion)>,
        ) {
            let _ = (world, canvas, only_smooth);
            out.clear();
        }

        fn has_moving_scroll_tracks(&self, world: &World, canvas: Entity, now: f64) -> bool {
            let _ = (world, canvas, now);
            false
        }
    }

    /// World resource registering the active UI motion/track host.
    #[derive(Clone, Copy)]
    pub struct UIMotionPort {
        host: &'static dyn UIMotionHost,
    }

    impl UIMotionPort {
        pub const fn new(host: &'static dyn UIMotionHost) -> Self {
            Self { host }
        }

        pub fn host(self) -> &'static dyn UIMotionHost {
            self.host
        }
    }

    impl Resource for UIMotionPort {}
}

#[cfg(feature = "ecs")]
pub use ecs_ports::{UIMotionHost, UIMotionPort, UIPropertyBackend, UIPropertyPort};

#[cfg(test)]
#[path = "tests/motion/mod.rs"]
mod tests;
