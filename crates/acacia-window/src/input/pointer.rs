//! Per-window pointer identity and the facts one pointer carries.
//!
//! A window's pointers are its mouse cursor plus every touch contact and pen
//! the platform reports for it. Each keeps its own identity, position, held
//! buttons and pressure; nothing collapses a contact onto the cursor.

use crate::PointerButton;

/// Identity of one pointer on a window.
///
/// A platform reports at most one mouse cursor per window; touch contacts and
/// pens carry their own identities and never collapse onto the mouse.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PointerId(pub u64);

impl PointerId {
    /// The system mouse cursor.
    pub const MOUSE: Self = Self(0);

    pub fn is_mouse(self) -> bool {
        self == Self::MOUSE
    }
}

/// Device kind behind a pointer.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PointerKind {
    /// An indirect device such as a mouse or trackpad.
    #[default]
    Mouse,
    /// A direct touch contact.
    Touch,
    /// A stylus or pen.
    Pen,
    /// A three-dimensional ray pointer targeting world-space or XR UI.
    Ray,
}

/// Which pointer buttons are held, as a mask over [`PointerButton`].
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PointerButtons(u8);

impl PointerButtons {
    pub const EMPTY: Self = Self(0);

    pub fn bits(self) -> u8 {
        self.0
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn contains(self, button: PointerButton) -> bool {
        self.0 & button.bit() != 0
    }

    pub fn insert(&mut self, button: PointerButton) {
        self.0 |= button.bit();
    }

    pub fn remove(&mut self, button: PointerButton) {
        self.0 &= !button.bit();
    }

    pub fn clear(&mut self) {
        self.0 = 0;
    }

    /// Held buttons in declaration order.
    pub fn iter(self) -> impl Iterator<Item = PointerButton> {
        const ALL: [PointerButton; 6] = [
            PointerButton::Left,
            PointerButton::Right,
            PointerButton::Middle,
            PointerButton::Other,
            PointerButton::Back,
            PointerButton::Forward,
        ];
        ALL.into_iter().filter(move |button| self.contains(*button))
    }
}

impl PointerButton {
    fn bit(self) -> u8 {
        match self {
            Self::Left => 0b0001,
            Self::Right => 0b0010,
            Self::Middle => 0b0100,
            Self::Other => 0b1000,
            Self::Back => 0b1_0000,
            Self::Forward => 0b10_0000,
        }
    }

    /// The raw control name gameplay input knows this button by. A button the
    /// platform could not name has no control and reports `None`.
    pub fn control_name(self) -> Option<&'static str> {
        match self {
            Self::Left => Some("LeftButton"),
            Self::Right => Some("RightButton"),
            Self::Middle => Some("MiddleButton"),
            Self::Other => None,
            Self::Back => Some("Button4"),
            Self::Forward => Some("Button5"),
        }
    }

    /// The button one raw control name means, for a host that drives a window
    /// by name rather than by platform event.
    pub fn from_control_name(name: &str) -> Option<Self> {
        match name {
            "LeftButton" => Some(Self::Left),
            "RightButton" => Some(Self::Right),
            "MiddleButton" => Some(Self::Middle),
            "Button4" => Some(Self::Back),
            "Button5" => Some(Self::Forward),
            _ => None,
        }
    }
}

/// One pointer-button edge reported inside the frame, in arrival order.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindowButtonTransition {
    pub button: PointerButton,
    pub pressed: bool,
    /// Whether the press ended without the pointer letting go: the platform
    /// cancelled it, or the window can no longer follow it to its release.
    pub canceled: bool,
    /// Arrival order among this window's pointer-button edges.
    pub sequence: usize,
    /// Pointer state at this edge, before a later event can move it elsewhere.
    pub sample: WindowPointerSample,
}

/// Three-dimensional pointer ray in world space (origin and unit/forward direction).
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct WindowPointerRay {
    pub origin: [f32; 3],
    pub direction: [f32; 3],
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct WindowPointerSample {
    pub position: [f32; 2],
    pub buttons: PointerButtons,
    pub pressure: f32,
    /// Whether the pointer had left the window. Its position is the last one
    /// reported inside, and it is over nothing there.
    pub outside: bool,
    /// Optional 3D world-space ray carried by `PointerKind::Ray` pointers.
    pub ray: Option<WindowPointerRay>,
}

/// What one wheel report counts in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowWheelUnit {
    /// Lines, which is what a wheel that clicks through notches reports.
    Lines,
    /// Physical window pixels, which is what a trackpad reports.
    Pixels,
}

impl WindowWheelUnit {
    /// How far one line carries content, in logical pixels.
    pub const LINE: f32 = 60.0;
}

/// Where one wheel report stands in the gesture that sent it.
///
/// A wheel that clicks through notches reports every notch as `Moved`. A
/// trackpad opens a gesture with `Started`, reports each movement as `Moved`
/// and closes it with `Ended` when the fingers lift; momentum the platform adds
/// after the lift arrives as a gesture of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowWheelPhase {
    Started,
    Moved,
    Ended,
    Cancelled,
}

/// One wheel report, as the platform sent it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindowWheel {
    pub unit: WindowWheelUnit,
    pub phase: WindowWheelPhase,
    /// Movement counted in `unit`. A positive delta moves the content right
    /// and down.
    pub delta: [f32; 2],
}

impl WindowWheel {
    /// How far this report carries content, in logical pixels on a window
    /// drawn at `scale_factor`.
    ///
    /// A line carries [`WindowWheelUnit::LINE`] at any scale, and a pixel is
    /// the physical pixel it was reported as.
    pub fn travel(&self, scale_factor: f32) -> [f32; 2] {
        self.delta.map(|delta| match self.unit {
            WindowWheelUnit::Lines => delta * WindowWheelUnit::LINE,
            WindowWheelUnit::Pixels => delta / scale_factor,
        })
    }
}

/// The platform's double-click limits: the longest gap between two clicks,
/// and the farthest the pointer may drift from the first, that still make
/// one streak.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindowDoubleClickConfig {
    pub interval_secs: f64,
    /// In logical window pixels.
    pub slop_logical: f32,
}

impl Default for WindowDoubleClickConfig {
    /// Half a second and five pixels, where the platform does not say.
    fn default() -> Self {
        Self {
            interval_secs: 0.5,
            slop_logical: 5.0,
        }
    }
}

/// Retained facts for one pointer on one window.
///
/// `position`, `buttons` and whether the pointer is outside survive across
/// frames; `transitions`, the wheel, and `moved` describe only the current
/// frame and are reset by [`crate::WindowInputFrame::begin_frame`].
#[derive(Debug, Clone, PartialEq)]
pub struct WindowPointer {
    id: PointerId,
    kind: PointerKind,
    position: [f32; 2],
    ray: Option<WindowPointerRay>,
    frame_start: WindowPointerSample,
    reported_pressure: Option<f32>,
    buttons: PointerButtons,
    transitions: Vec<WindowButtonTransition>,
    wheels: Vec<WindowWheel>,
    /// Raw device motion over this frame, added up.
    motion: [f32; 2],
    moved: bool,
    outside: bool,
    /// The held press left the window. Cleared when the press ends.
    left_while_held: bool,
    /// The window lost focus while the press was held. Cleared when the press
    /// ends.
    focus_lost_while_held: bool,
}

impl WindowPointer {
    pub(super) fn new(id: PointerId, kind: PointerKind) -> Self {
        Self {
            id,
            kind,
            position: [0.0, 0.0],
            ray: None,
            frame_start: WindowPointerSample::default(),
            reported_pressure: None,
            buttons: PointerButtons::EMPTY,
            transitions: Vec::new(),
            wheels: Vec::new(),
            motion: [0.0, 0.0],
            moved: false,
            outside: false,
            left_while_held: false,
            focus_lost_while_held: false,
        }
    }

    pub fn id(&self) -> PointerId {
        self.id
    }

    pub fn kind(&self) -> PointerKind {
        self.kind
    }

    /// Latest reported position in physical window pixels.
    pub fn position(&self) -> [f32; 2] {
        self.position
    }

    /// Retained state before this frame received its first event.
    pub fn frame_start(&self) -> WindowPointerSample {
        self.frame_start
    }

    pub fn ray(&self) -> Option<WindowPointerRay> {
        self.ray
    }

    pub fn sample(&self) -> WindowPointerSample {
        WindowPointerSample {
            position: self.position,
            buttons: self.buttons,
            pressure: self.pressure(),
            outside: self.outside,
            ray: self.ray,
        }
    }

    /// Record one position report, with the force the device sent alongside it.
    /// A pointer reported at a position is inside the window again.
    pub(super) fn report_position(&mut self, position: [f32; 2], pressure: Option<f32>) {
        self.position = position;
        self.ray = None;
        self.moved = true;
        self.outside = false;
        if let Some(pressure) = pressure {
            self.reported_pressure = Some(pressure.clamp(0.0, 1.0));
        }
    }

    pub(super) fn report_ray_position(&mut self, ray: WindowPointerRay, position: [f32; 2], pressure: Option<f32>) {
        self.position = position;
        self.ray = Some(ray);
        self.moved = true;
        self.outside = false;
        if let Some(pressure) = pressure {
            self.reported_pressure = Some(pressure.clamp(0.0, 1.0));
        }
    }

    /// Movement inside this frame, in physical window pixels: the distance
    /// from where the pointer stood when the frame opened to where it stands
    /// now. A pointer that did not move reports `[0.0, 0.0]`.
    pub fn delta(&self) -> [f32; 2] {
        [
            self.position[0] - self.frame_start.position[0],
            self.position[1] - self.frame_start.position[1],
        ]
    }

    /// Contact pressure in `[0, 1]`.
    ///
    /// A device with a force sensor (touch, pen) reports its own value. A
    /// device without one has no pressure to report, so a held button reads as
    /// full pressure and an idle pointer as none -- the same rule every
    /// consumer would otherwise reinvent.
    pub fn pressure(&self) -> f32 {
        match self.reported_pressure {
            Some(pressure) => pressure,
            None if self.buttons.is_empty() => 0.0,
            None => 1.0,
        }
    }

    /// Whether the pointer reported a position inside this frame.
    pub fn moved(&self) -> bool {
        self.moved
    }

    /// Whether the pointer has left the window. It keeps the last position it
    /// was reported at, over nothing, until it is reported inside again.
    pub fn is_outside(&self) -> bool {
        self.outside
    }

    pub fn buttons(&self) -> PointerButtons {
        self.buttons
    }

    pub fn is_held(&self, button: PointerButton) -> bool {
        self.buttons.contains(button)
    }

    /// Button edges reported inside this frame, in arrival order.
    pub fn transitions(&self) -> &[WindowButtonTransition] {
        &self.transitions
    }

    pub fn pressed_this_frame(&self, button: PointerButton) -> bool {
        self.transitions
            .iter()
            .any(|edge| edge.button == button && edge.pressed)
    }

    pub fn released_this_frame(&self, button: PointerButton) -> bool {
        self.transitions
            .iter()
            .any(|edge| edge.button == button && !edge.pressed)
    }

    /// Wheel reports received inside this frame, in arrival order, each with
    /// the gesture phase it was sent in. A report that moves nothing still
    /// marks its phase.
    pub fn wheels(&self) -> &[WindowWheel] {
        &self.wheels
    }

    /// Wheel movement over this frame, as it was reported: every report's
    /// delta added together, whichever unit it counted in.
    pub fn wheel(&self) -> [f32; 2] {
        self.wheels.iter().fold([0.0, 0.0], |sum, wheel| {
            [sum[0] + wheel.delta[0], sum[1] + wheel.delta[1]]
        })
    }

    /// How far this frame's wheel movement carries content, in logical pixels
    /// on a window drawn at `scale_factor`: every report's
    /// [`WindowWheel::travel`] added together. The sign is the platform's: a
    /// positive travel moves the content right and down.
    pub fn wheel_travel(&self, scale_factor: f32) -> [f32; 2] {
        self.wheels.iter().fold([0.0, 0.0], |sum, wheel| {
            let travel = wheel.travel(scale_factor);
            [sum[0] + travel[0], sum[1] + travel[1]]
        })
    }

    /// Raw device motion over this frame, every report added together. A
    /// mouse reports it while its window holds the cursor, so it goes on
    /// where a locked cursor stays put. It moves no cursor: [`Self::position`]
    /// and [`Self::delta`] stay where the pointer was reported.
    pub fn motion(&self) -> [f32; 2] {
        self.motion
    }

    pub(super) fn push_wheel(&mut self, wheel: WindowWheel) {
        self.wheels.push(wheel);
    }

    pub(super) fn add_motion(&mut self, delta: [f32; 2]) {
        self.motion = [self.motion[0] + delta[0], self.motion[1] + delta[1]];
    }

    pub(super) fn begin_frame(&mut self) {
        self.transitions.clear();
        self.wheels.clear();
        self.motion = [0.0, 0.0];
        self.moved = false;
        self.frame_start = self.sample();
    }

    /// The pointer left the window.
    ///
    /// A pointer holding a button stays the window's until it lets go, so
    /// leaving means nothing yet -- unless `ends_press` says leaving ended the
    /// press, or the window lost focus while the press was held, either of
    /// which releases every button outside. A pointer holding nothing is over
    /// nothing from here on.
    pub(super) fn leave(&mut self, ends_press: bool, sequence: &mut usize) {
        if !ends_press && !self.buttons.is_empty() && !self.focus_lost_while_held {
            self.left_while_held = true;
            return;
        }
        self.end_press_outside(sequence);
    }

    /// The window lost focus.
    ///
    /// A held press stays held: the platform keeps following a pointer that
    /// pressed here and reports its release here. It may no longer do so once
    /// the pointer is outside the window as well, so a press that left the
    /// window, or leaves it from now on, releases every button outside rather
    /// than stay down for good.
    pub(super) fn lose_focus(&mut self, sequence: &mut usize) {
        if self.buttons.is_empty() {
            return;
        }
        if self.left_while_held {
            self.end_press_outside(sequence);
        } else {
            self.focus_lost_while_held = true;
        }
    }

    /// The platform cancelled the pointer's press. A touch or pen contact is
    /// gone with it, so it is over nothing from here on; a mouse stays where
    /// it is.
    pub(super) fn cancel(&mut self, kind: PointerKind, sequence: &mut usize) {
        if kind != PointerKind::Mouse {
            self.outside = true;
        }
        self.cancel_all(sequence);
    }

    /// A press the window can no longer follow to its release is cancelled,
    /// not released: the pointer never let go here.
    fn end_press_outside(&mut self, sequence: &mut usize) {
        self.outside = true;
        self.cancel_all(sequence);
    }

    pub(super) fn set_button(&mut self, button: PointerButton, pressed: bool, sequence: usize) {
        self.edge(button, pressed, false, sequence);
    }

    fn edge(&mut self, button: PointerButton, pressed: bool, canceled: bool, sequence: usize) {
        // A platform may repeat a press it already reported; only a real state
        // change is an edge.
        if self.buttons.contains(button) == pressed {
            return;
        }
        if pressed {
            self.buttons.insert(button);
        } else {
            self.buttons.remove(button);
            // A contact that lifted presses nothing: the force it last
            // reported belongs to the contact that ended, not to the pointer
            // resting at that position.
            if self.buttons.is_empty() {
                self.reported_pressure = None;
                self.left_while_held = false;
                self.focus_lost_while_held = false;
            }
        }
        self.transitions.push(WindowButtonTransition {
            button,
            pressed,
            canceled,
            sequence,
            sample: self.sample(),
        });
    }

    fn cancel_all(&mut self, sequence: &mut usize) {
        for button in self.buttons.iter() {
            self.edge(button, false, true, *sequence);
            *sequence += 1;
        }
        self.reported_pressure = None;
    }
}
