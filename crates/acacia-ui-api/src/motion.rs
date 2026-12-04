//! Animation and UI property ports bridging UI presentation and the unified
//! tween/animation runtime without cross-package coupling.

use std::any::Any;
use std::fmt::Debug;
use std::sync::Arc;

use acacia_curve::{Ease, ValueCurve};
use acacia_value::Value;

use crate::ids::{UiElementId, UiPropertyId};

/// Schedule set label for UI systems running before late-update tween/track advancement.
pub const UI_PRE_STYLE_SET: &str = "ui_pre_style";
/// Schedule set label for UI style resolution and restyle reconciliation.
pub const UI_STYLE_SET: &str = "ui_style_resolution";
/// Schedule set label for UI layout, shaping, accessibility, and motion frame demand.
pub const UI_POST_STYLE_SET: &str = "ui_post_style";
/// Schedule set label matching `TweenPlugin`'s late-update advancement pass.
pub const TWEEN_LATE_ADVANCE_SET: &str = "acacia_tween_advance";

/// Priority layer for writes targeting one `(canvas, element, property)`.
///
/// Higher-discriminant layers override lower ones above the base cascaded style:
/// `Timeline` overrides `Script`, which overrides `CssTransition`, which overrides
/// `CssAnimation`.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum UiPropertyWriteLayer {
    CssAnimation = 0,
    CssTransition = 1,
    Script = 2,
    Timeline = 3,
}

/// Target UI property driven by CSS transitions, CSS `@keyframes`, or timelines.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum UiAnimTarget {
    /// Canonical UI style longhand.
    Longhand(UiPropertyId),
    /// Custom UI shader material parameter (`material-<name>`).
    MaterialProperty(String),
}

impl UiAnimTarget {
    /// Canonical longhand identifier when this target drives a CSS longhand.
    pub const fn longhand(&self) -> Option<UiPropertyId> {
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

impl From<UiPropertyId> for UiAnimTarget {
    fn from(id: UiPropertyId) -> Self {
        Self::Longhand(id)
    }
}

/// Failure modes raised by the UI property backend.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiPropertyError {
    TargetDestroyed,
    BindingInvalidated,
    UnsupportedProperty,
}

/// Canonical runtime representation a UI longhand maps to when animated.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UiPropertyValueShape {
    Number,
    Pixels,
    Radians,
    Position,
    Scale,
    Color { linear: bool },
}

/// CSS `animation-iteration-count` runtime form carried across the motion port.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UiIterationCount {
    Finite(f32),
    Infinite,
}

impl UiIterationCount {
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
pub enum UiPlaybackDirection {
    Normal,
    Reverse,
    Alternate,
    AlternateReverse,
}

impl UiPlaybackDirection {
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
pub enum UiFillMode {
    None,
    Forwards,
    Backwards,
    Both,
}

impl UiFillMode {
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
pub enum UiPlayState {
    Running,
    Paused,
}

/// Compiled curve and cascaded baseline for one UI target inside a `@keyframes` track.
#[derive(Clone, Debug, PartialEq)]
pub struct UiPropertyTrackCurve {
    pub target: UiAnimTarget,
    pub curve: ValueCurve,
    pub baseline: Option<Value>,
}

/// Compiled CSS `@keyframes` entry handed from style resolution to the animation runtime.
#[derive(Clone, Debug, PartialEq)]
pub struct UiKeyframeTrackInput {
    pub name: String,
    pub tracks: Arc<[UiPropertyTrackCurve]>,
    pub duration_secs: f32,
    pub delay_secs: f32,
    pub iteration_count: UiIterationCount,
    pub direction: UiPlaybackDirection,
    pub fill: UiFillMode,
    pub play_state: UiPlayState,
    pub timing: Ease,
}

/// One CSS `transition-*` property candidate reported by style resolution.
#[derive(Clone, Debug, PartialEq)]
pub struct UiTransitionCandidate {
    pub target: UiAnimTarget,
    /// Property ID carried on transition lifecycle events (`UiEventKey::transition`).
    pub event_property: UiPropertyId,
    pub old_value: Option<Value>,
    pub new_value: Option<Value>,
    pub duration_secs: f32,
    pub delay_secs: f32,
    pub timing: Ease,
}

/// One UI property write produced by a CSS animation, CSS transition, or timeline pass.
#[derive(Clone, Debug, PartialEq)]
pub struct UiCssPropertyWrite {
    pub element: UiElementId,
    pub target: UiAnimTarget,
    /// Cascade layer producing this write (`CssAnimation` vs `CssTransition`).
    pub layer: UiPropertyWriteLayer,
    /// `Some(value)` writes the property; `None` restores the cascaded style
    /// or clears an absent custom material parameter.
    pub value: Option<Value>,
    /// True while the driving animation/transition on this property is still running.
    pub moving: bool,
    /// Whether non-composited UI damage should be marked for this write.
    pub damage: bool,
}

/// Opaque UI reservation token held across a tween's lifetime.
pub trait UiReservationToken: Send + Sync + Debug + Any {
    fn as_any(&self) -> &dyn Any;
}

/// Opaque UI snapshot buffer supporting in-place zero-allocation refreshes.
pub trait UiPropertySnapshot: Send + Sync + Debug + Any {
    fn property(&self) -> UiPropertyId;
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
}

#[cfg(feature = "ecs")]
mod ecs_ports {
    use super::*;
    use crate::action::UiEventKey;
    use acacia_core::{ClockId, Entity};
    use acacia_ecs::{Resource, World};
    use acacia_value::ValueShape;

    /// Backend implemented by the UI mount system to read, write, restore, and emit events
    /// for animated UI properties and custom UI material parameters without exposing UI
    /// internals to the tween runtime.
    pub trait UiPropertyBackend: Send + Sync + 'static {
        fn validate(
            &self,
            world: &World,
            canvas: Entity,
            element: UiElementId,
            property: UiPropertyId,
            reservation: Option<&dyn UiReservationToken>,
        ) -> Result<(), UiPropertyError>;

        fn reserve(
            &self,
            world: &mut World,
            canvas: Entity,
            element: UiElementId,
            property: UiPropertyId,
        ) -> Result<Box<dyn UiReservationToken>, UiPropertyError>;

        fn resolve_shape(
            &self,
            property: UiPropertyId,
            shape: ValueShape,
        ) -> Result<UiPropertyValueShape, UiPropertyError>;

        fn accepts(&self, property: UiPropertyId, shape: UiPropertyValueShape, value: Value) -> bool;

        fn read_value(
            &self,
            world: &World,
            canvas: Entity,
            element: UiElementId,
            property: UiPropertyId,
            shape: UiPropertyValueShape,
        ) -> Result<Option<Value>, UiPropertyError>;

        fn write_script_value(
            &self,
            world: &mut World,
            canvas: Entity,
            element: UiElementId,
            property: UiPropertyId,
            shape: UiPropertyValueShape,
            value: Value,
        ) -> Result<(), UiPropertyError>;

        fn capture_snapshot(
            &self,
            world: &World,
            canvas: Entity,
            element: UiElementId,
            property: UiPropertyId,
        ) -> Option<Box<dyn UiPropertySnapshot>>;

        fn refresh_snapshot(
            &self,
            world: &World,
            canvas: Entity,
            element: UiElementId,
            property: UiPropertyId,
            snapshot: &mut dyn UiPropertySnapshot,
        );

        fn restore_snapshot(
            &self,
            world: &mut World,
            canvas: Entity,
            element: UiElementId,
            snapshot: &dyn UiPropertySnapshot,
        ) -> Result<(), UiPropertyError>;

        fn material_resolve(
            &self,
            world: &World,
            canvas: Entity,
            element: UiElementId,
            parameter: &str,
            shape: ValueShape,
        ) -> Result<bool, UiPropertyError>;

        fn material_validate(
            &self,
            world: &World,
            canvas: Entity,
            element: UiElementId,
            parameter: &str,
            reservation: Option<&dyn UiReservationToken>,
        ) -> Result<(), UiPropertyError>;

        fn material_reserve(
            &self,
            world: &mut World,
            canvas: Entity,
            element: UiElementId,
            parameter: &str,
        ) -> Result<Box<dyn UiReservationToken>, UiPropertyError>;

        fn material_read(
            &self,
            world: &World,
            canvas: Entity,
            element: UiElementId,
            parameter: &str,
            shape: ValueShape,
            preview_active: bool,
        ) -> Result<Value, UiPropertyError>;

        #[allow(clippy::too_many_arguments)]
        fn material_write(
            &self,
            world: &mut World,
            canvas: Entity,
            element: UiElementId,
            parameter: &str,
            shape: ValueShape,
            stored_is_color: bool,
            value: Value,
        ) -> Result<(), UiPropertyError>;

        fn material_capture_snapshot(
            &self,
            world: &World,
            canvas: Entity,
            element: UiElementId,
            parameter: &str,
        ) -> Option<Box<dyn UiPropertySnapshot>>;

        fn material_refresh_snapshot(
            &self,
            world: &World,
            canvas: Entity,
            element: UiElementId,
            parameter: &str,
            snapshot: &mut dyn UiPropertySnapshot,
        );

        fn material_restore_snapshot(
            &self,
            world: &mut World,
            canvas: Entity,
            element: UiElementId,
            parameter: &str,
            snapshot: &dyn UiPropertySnapshot,
        ) -> Result<(), UiPropertyError>;

        fn is_element_alive(&self, world: &World, canvas: Entity, element: UiElementId) -> bool;

        fn canvas_effective_clock(&self, world: &World, canvas: Entity) -> Option<ClockId>;

        fn is_immediate_suppressed(
            &self,
            world: &World,
            canvas: Entity,
            element: UiElementId,
            target: &UiAnimTarget,
        ) -> bool;

        /// Interpolate two animated values according to `target`'s CSS rules.
        fn interpolate_target(&self, target: &UiAnimTarget, from: &Value, to: &Value, progress: f32) -> Value {
            let _ = target;
            acacia_value::interpolate(from, to, progress)
        }

        fn apply_track_writes(
            &self,
            world: &mut World,
            canvas: Entity,
            writes: &[UiCssPropertyWrite],
            finalize_composited_nodes: &[UiElementId],
        );

        fn publish_motion_events(&self, world: &mut World, canvas: Entity, events: &[(UiElementId, UiEventKey)]);

        fn write_layer_value(
            &self,
            world: &mut World,
            canvas: Entity,
            element: UiElementId,
            target: &UiAnimTarget,
            value: Value,
            mark_damage: bool,
        ) -> Result<(), UiPropertyError>;

        fn set_timeline_override(
            &self,
            _world: &mut World,
            _canvas: Entity,
            _element: UiElementId,
            _target: &UiAnimTarget,
            _active: bool,
        ) {
        }

        fn clear_timeline_overrides(&self, _world: &mut World, _canvas: Entity) {}
    }

    /// World resource registering the active UI property backend.
    #[derive(Clone, Copy)]
    pub struct UiPropertyPort {
        backend: &'static dyn UiPropertyBackend,
    }

    impl UiPropertyPort {
        pub const fn new(backend: &'static dyn UiPropertyBackend) -> Self {
            Self { backend }
        }

        pub fn backend(self) -> &'static dyn UiPropertyBackend {
            self.backend
        }
    }

    impl Resource for UiPropertyPort {}

    /// Host implemented by the animation/tween runtime to reconcile and drive UI CSS
    /// transitions, `@keyframes` tracks, and higher-priority timeline overrides.
    pub trait UiMotionHost: Send + Sync + 'static {
        fn collect_canvas_transition_elements(&self, world: &World, canvas: Entity, out: &mut Vec<UiElementId>);

        #[allow(clippy::too_many_arguments)]
        fn reconcile_element_transitions(
            &self,
            world: &mut World,
            canvas: Entity,
            clock: ClockId,
            element: UiElementId,
            reduced_motion: bool,
            suppressed: &[UiAnimTarget],
            candidates: &[UiTransitionCandidate],
        );

        #[allow(clippy::too_many_arguments)]
        fn reconcile_element_animations(
            &self,
            world: &mut World,
            canvas: Entity,
            clock: ClockId,
            element: UiElementId,
            reduced_motion: bool,
            inputs: &[UiKeyframeTrackInput],
        );

        fn flush_restyled_elements(&self, world: &mut World, canvas: Entity, clock: ClockId, elements: &[UiElementId]);

        fn sync_canvas_clock(&self, world: &mut World, canvas: Entity, clock: ClockId);

        fn clear_canvas(&self, world: &mut World, canvas: Entity);

        fn prune_element(&self, world: &mut World, canvas: Entity, element: UiElementId);

        fn has_moving_tracks(&self, world: &World, canvas: Entity) -> bool;

        fn set_timeline_override(
            &self,
            world: &mut World,
            canvas: Entity,
            element: UiElementId,
            target: &UiAnimTarget,
            active: bool,
        );
    }

    /// World resource registering the active UI motion/track host.
    #[derive(Clone, Copy)]
    pub struct UiMotionPort {
        host: &'static dyn UiMotionHost,
    }

    impl UiMotionPort {
        pub const fn new(host: &'static dyn UiMotionHost) -> Self {
            Self { host }
        }

        pub fn host(self) -> &'static dyn UiMotionHost {
            self.host
        }
    }

    impl Resource for UiMotionPort {}
}

#[cfg(feature = "ecs")]
pub use ecs_ports::{UiMotionHost, UiMotionPort, UiPropertyBackend, UiPropertyPort};

#[cfg(test)]
#[path = "tests/motion/mod.rs"]
mod tests;
