//! Shared direct-pointer gesture recognition (tap, pan, pinch) for gameplay and UI.
//!
//! One recognizer owns contact tracking, drag-slop/pan-slop/pinch-slop rules, and
//! axis/pinch policy arbitration. Gameplay windows feed direct pointers through
//! [`GestureRecognizer::recognize_gameplay`], and UI canvases execute the same
//! state machine through [`SharedUiGesturePort`] implementing [`UiGesturePort`].

use std::sync::{Arc, Mutex};

use acacia_input_core::window_feed::{FeedPointer, FeedPointerKind};
use acacia_ui_api::abi::UiUnitScalar;
use acacia_ui_api::action::{UiActionPinch, UiEventPhase};
use acacia_ui_api::ids::UiPointerId;
use acacia_ui_api::input::{UiPointerButton, UiPointerButtons, UiPointerFacts, UiPointerType};
use acacia_ui_api::input_port::{
    UiGestureContactInput, UiGestureEnv, UiGestureEvent, UiGestureOutput, UiGesturePort, UiInputPointerFrame, UiPanned,
};

use crate::hash::HashMap;

/// Maximum pointer travel (in logical pixels) allowed for a tap.
pub const TAP_SLOP: f32 = 8.0;
/// Minimum permitted travel (in logical pixels) required to open a pan.
pub const PAN_SLOP: f32 = 8.0;
/// Minimum pair separation change (in logical pixels) required to open a pinch.
pub const PINCH_SLOP: f32 = 8.0;
/// Minimum pair rotation change (in radians, ~5 degrees) required to open a pinch.
pub const PINCH_ROTATION_SLOP: f32 = 0.087;

/// Phase of a gameplay gesture transition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GesturePhase {
    Started,
    Updated,
    Ended,
    Canceled,
}

impl From<GesturePhase> for UiEventPhase {
    fn from(phase: GesturePhase) -> Self {
        match phase {
            GesturePhase::Started => UiEventPhase::Start,
            GesturePhase::Updated => UiEventPhase::Update,
            GesturePhase::Ended => UiEventPhase::End,
            GesturePhase::Canceled => UiEventPhase::Cancel,
        }
    }
}

/// Permitted gestures on one tracked contact.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GesturePermissions {
    pub pan_x: bool,
    pub pan_y: bool,
    pub pinch: bool,
}

impl GesturePermissions {
    pub const ALL: Self = Self {
        pan_x: true,
        pan_y: true,
        pinch: true,
    };

    fn permitted(self, movement: [f32; 2]) -> [f32; 2] {
        [
            if self.pan_x { movement[0] } else { 0.0 },
            if self.pan_y { movement[1] } else { 0.0 },
        ]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ContactRole {
    Undecided,
    Panning,
    Pinching,
    Spent,
}

#[derive(Clone, Copy, Debug)]
struct Contact {
    pointer: u64,
    pointer_type: UiPointerType,
    node: u32,
    origin: [f32; 2],
    position: [f32; 2],
    buttons: UiPointerButtons,
    pressure: UiUnitScalar,
    click_count: u32,
    disclosure: bool,
    permissions: GesturePermissions,
    role: ContactRole,
}

impl Contact {
    fn travel(self) -> [f32; 2] {
        [self.position[0] - self.origin[0], self.position[1] - self.origin[1]]
    }

    fn resting_facts(self, button: UiPointerButton) -> UiPointerFacts {
        UiPointerFacts {
            pointer: UiPointerId::new(self.pointer),
            pointer_type: self.pointer_type,
            button,
            buttons: UiPointerButtons::EMPTY,
            window_x: self.position[0],
            window_y: self.position[1],
            delta_x: 0.0,
            delta_y: 0.0,
            pressure: UiUnitScalar::ZERO,
            click_count: self.click_count.max(1),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct PanState {
    pointer: u64,
    node: u32,
}

#[derive(Clone, Copy, Debug)]
struct PinchState {
    pointers: [u64; 2],
    node: u32,
    start_distance: f32,
    start_angle: f32,
    active: bool,
    reported: UiActionPinch,
}

#[derive(Clone, Copy, Debug)]
struct PointerSample {
    pointer: u64,
    pointer_type: UiPointerType,
    position: Option<[f32; 2]>,
    delta: [f32; 2],
    any_held: bool,
    /// The platform cancelled the contact's press this step.
    canceled: bool,
    buttons: UiPointerButtons,
    pressure: UiUnitScalar,
    click_count: u32,
}

impl PointerSample {
    fn moving_facts(self, delta: [f32; 2]) -> UiPointerFacts {
        let pos = self.position.unwrap_or([0.0, 0.0]);
        UiPointerFacts {
            pointer: UiPointerId::new(self.pointer),
            pointer_type: self.pointer_type,
            button: UiPointerButton::None,
            buttons: self.buttons,
            window_x: pos[0],
            window_y: pos[1],
            delta_x: delta[0],
            delta_y: delta[1],
            pressure: self.pressure,
            click_count: self.click_count.max(1),
        }
    }
}

/// Gameplay pan sample emitted when a touch contact pans across a window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GameplayPan {
    pub phase: GesturePhase,
    pub pointer: u64,
    pub position: [f32; 2],
    pub delta: [f32; 2],
}

/// Gameplay pinch sample emitted when two touch contacts pinch/rotate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GameplayPinch {
    pub phase: GesturePhase,
    pub pointers: [u64; 2],
    pub center: [f32; 2],
    pub scale: f32,
    pub rotation_radians: f32,
}

/// Gameplay tap emitted when a direct contact lifts within tap slop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GameplayTap {
    pub pointer: u64,
    pub position: [f32; 2],
}

/// Per-window recognized gameplay gestures for the latest frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GameplayGestureFrame {
    pub taps: Vec<GameplayTap>,
    pub pans: Vec<GameplayPan>,
    pub pinches: Vec<GameplayPinch>,
}

trait SurfaceEnv {
    fn accepts_input(&self, node: u32) -> bool;
    fn common_ancestor(&self, a: u32, b: u32) -> u32;
    fn release_lands(&self, node: u32, position: [f32; 2]) -> bool;
}

struct GameplayEnv;

impl SurfaceEnv for GameplayEnv {
    fn accepts_input(&self, _node: u32) -> bool {
        true
    }
    fn common_ancestor(&self, _a: u32, _b: u32) -> u32 {
        0
    }
    fn release_lands(&self, _node: u32, _position: [f32; 2]) -> bool {
        true
    }
}

struct PortEnv<'a>(&'a dyn UiGestureEnv);

impl SurfaceEnv for PortEnv<'_> {
    fn accepts_input(&self, node: u32) -> bool {
        self.0.accepts_input(node)
    }
    fn common_ancestor(&self, a: u32, b: u32) -> u32 {
        self.0.common_ancestor(a, b)
    }
    fn release_lands(&self, node: u32, position: [f32; 2]) -> bool {
        self.0.release_lands(node, position)
    }
}

#[derive(Default)]
struct SurfaceGestures {
    contacts: Vec<Contact>,
    pan: Option<PanState>,
    pinch: Option<PinchState>,
}

impl SurfaceGestures {
    fn contact(&self, pointer: u64) -> Option<Contact> {
        self.contacts.iter().find(|held| held.pointer == pointer).copied()
    }

    fn commit(&mut self, pointer: u64, role: ContactRole) {
        if let Some(contact) = self.contacts.iter_mut().find(|contact| contact.pointer == pointer) {
            contact.role = role;
        }
    }

    fn forget_nodes(&mut self, nodes: &[u32]) {
        self.contacts.retain(|contact| !nodes.contains(&contact.node));
        if self.pan.is_some_and(|pan| nodes.contains(&pan.node)) {
            self.pan = None;
        }
        if self.pinch.is_some_and(|pinch| {
            nodes.contains(&pinch.node) || pinch.pointers.iter().any(|pointer| self.contact(*pointer).is_none())
        }) {
            self.pinch = None;
        }
    }

    fn recognize(
        &mut self,
        samples: &[PointerSample],
        new_contacts: &[UiGestureContactInput],
        env: &dyn SurfaceEnv,
    ) -> UiGestureOutput {
        for input in new_contacts {
            let ptr = input.pointer.value();
            if input.spent_by_drag {
                self.commit(ptr, ContactRole::Spent);
            }
            if matches!(input.pointer_type, UiPointerType::Mouse | UiPointerType::Ray) || !input.down {
                continue;
            }
            self.contacts.retain(|contact| contact.pointer != ptr);
            self.contacts.push(Contact {
                pointer: ptr,
                pointer_type: input.pointer_type,
                node: input.node,
                origin: input.position,
                position: input.position,
                buttons: input.buttons,
                pressure: input.pressure,
                click_count: input.click_count.max(1),
                disclosure: input.disclosure,
                permissions: GesturePermissions {
                    pan_x: input.can_pan_x,
                    pan_y: input.can_pan_y,
                    pinch: input.can_pinch,
                },
                role: if input.spent_by_drag {
                    ContactRole::Spent
                } else {
                    ContactRole::Undecided
                },
            });
        }

        for contact in &mut self.contacts {
            if let Some(sample) = samples.iter().find(|s| s.pointer == contact.pointer) {
                if let Some(pos) = sample.position {
                    contact.position = pos;
                }
                contact.buttons = sample.buttons;
                contact.pressure = sample.pressure;
                contact.click_count = sample.click_count.max(1);
            }
        }

        let mut events = Vec::new();
        self.update_pinch(samples, env, &mut events);
        let panned = self.update_pan(samples, env, &mut events);
        self.close_contacts(samples, env, &mut events);
        UiGestureOutput { events, panned }
    }

    fn update_pinch(&mut self, samples: &[PointerSample], env: &dyn SurfaceEnv, events: &mut Vec<UiGestureEvent>) {
        let Some(pinch) = self.pinch else {
            self.form_pinch(env);
            return;
        };
        let held = pinch
            .pointers
            .map(|ptr| self.contact(ptr).filter(|_| is_held(samples, ptr)));
        let [Some(first), Some(second)] = held else {
            let canceled = pinch.pointers.iter().any(|&ptr| is_canceled(samples, ptr));
            let phase = if env.accepts_input(pinch.node) && !canceled {
                UiEventPhase::End
            } else {
                UiEventPhase::Cancel
            };
            self.finish_pinch(phase, events);
            return;
        };
        if !env.accepts_input(pinch.node) {
            self.finish_pinch(UiEventPhase::Cancel, events);
            return;
        }
        let (distance, angle, center) = pair_geometry(first, second);
        if !pinch.active {
            if (distance - pinch.start_distance).abs() <= PINCH_SLOP
                && (angle - pinch.start_angle).abs() <= PINCH_ROTATION_SLOP
            {
                return;
            }
            let reported = UiActionPinch::identity(center[0], center[1]);
            self.pinch = Some(PinchState {
                start_distance: distance.max(f32::MIN_POSITIVE),
                start_angle: angle,
                active: true,
                reported,
                ..pinch
            });
            for pointer in pinch.pointers {
                self.commit(pointer, ContactRole::Pinching);
            }
            if self.pan.is_some_and(|pan| pinch.pointers.contains(&pan.pointer)) {
                self.finish_pan(UiEventPhase::Cancel, events);
            }
            events.push(UiGestureEvent::Pinch {
                phase: UiEventPhase::Start,
                node: pinch.node,
                pointers: pinch.pointers.map(UiPointerId::new),
                pinch: reported,
            });
            return;
        }
        let reported = UiActionPinch {
            center_x: center[0],
            center_y: center[1],
            scale: (distance / pinch.start_distance).max(f32::MIN_POSITIVE),
            rotation_radians: angle - pinch.start_angle,
        };
        if reported == pinch.reported {
            return;
        }
        self.pinch = Some(PinchState { reported, ..pinch });
        events.push(UiGestureEvent::Pinch {
            phase: UiEventPhase::Update,
            node: pinch.node,
            pointers: pinch.pointers.map(UiPointerId::new),
            pinch: reported,
        });
    }

    fn form_pinch(&mut self, env: &dyn SurfaceEnv) {
        let mut open = self
            .contacts
            .iter()
            .filter(|contact| contact.permissions.pinch && contact.role != ContactRole::Spent)
            .copied();
        let (Some(first), Some(second), None) = (open.next(), open.next(), open.next()) else {
            return;
        };
        let node = env.common_ancestor(first.node, second.node);
        if !env.accepts_input(node) {
            return;
        }
        let (distance, angle, center) = pair_geometry(first, second);
        self.pinch = Some(PinchState {
            pointers: [first.pointer, second.pointer],
            node,
            start_distance: distance.max(f32::MIN_POSITIVE),
            start_angle: angle,
            active: false,
            reported: UiActionPinch::identity(center[0], center[1]),
        });
    }

    fn finish_pinch(&mut self, phase: UiEventPhase, events: &mut Vec<UiGestureEvent>) {
        let Some(pinch) = self.pinch.take() else {
            return;
        };
        for pointer in pinch.pointers {
            self.commit(pointer, ContactRole::Spent);
        }
        if pinch.active {
            events.push(UiGestureEvent::Pinch {
                phase,
                node: pinch.node,
                pointers: pinch.pointers.map(UiPointerId::new),
                pinch: pinch.reported,
            });
        }
    }

    fn update_pan(
        &mut self,
        samples: &[PointerSample],
        env: &dyn SurfaceEnv,
        events: &mut Vec<UiGestureEvent>,
    ) -> UiPanned {
        let Some(pan) = self.pan else {
            self.start_pan(env, events);
            return UiPanned::Nothing;
        };
        if !env.accepts_input(pan.node) {
            self.finish_pan(UiEventPhase::Cancel, events);
            return UiPanned::Nothing;
        }
        if is_canceled(samples, pan.pointer) {
            // A cancelled contact never let go, so nothing flings.
            self.finish_pan(UiEventPhase::Cancel, events);
            return UiPanned::Nothing;
        }
        let held = self.contact(pan.pointer).filter(|_| is_held(samples, pan.pointer));
        let (Some(contact), Some(sample)) = (held, find_sample(samples, pan.pointer)) else {
            self.finish_pan(UiEventPhase::End, events);
            return UiPanned::Lifted;
        };
        let delta = contact.permissions.permitted(sample.delta);
        if delta == [0.0, 0.0] {
            return UiPanned::Resting;
        }
        events.push(UiGestureEvent::Pan {
            phase: UiEventPhase::Update,
            node: pan.node,
            facts: sample.moving_facts(delta),
        });
        UiPanned::Moved(pan.node, delta)
    }

    fn start_pan(&mut self, env: &dyn SurfaceEnv, events: &mut Vec<UiGestureEvent>) {
        let Some(contact) = self
            .contacts
            .iter()
            .find(|contact| {
                contact.role == ContactRole::Undecided
                    && length(contact.permissions.permitted(contact.travel())) > PAN_SLOP
                    && env.accepts_input(contact.node)
            })
            .copied()
        else {
            return;
        };
        self.commit(contact.pointer, ContactRole::Panning);
        self.pan = Some(PanState {
            pointer: contact.pointer,
            node: contact.node,
        });
        events.push(UiGestureEvent::Pan {
            phase: UiEventPhase::Start,
            node: contact.node,
            facts: contact.resting_facts(UiPointerButton::None),
        });
    }

    fn finish_pan(&mut self, phase: UiEventPhase, events: &mut Vec<UiGestureEvent>) {
        let Some(pan) = self.pan.take() else {
            return;
        };
        self.commit(pan.pointer, ContactRole::Spent);
        let Some(contact) = self.contact(pan.pointer) else {
            return;
        };
        events.push(UiGestureEvent::Pan {
            phase,
            node: pan.node,
            facts: contact.resting_facts(UiPointerButton::None),
        });
    }

    fn close_contacts(&mut self, samples: &[PointerSample], env: &dyn SurfaceEnv, events: &mut Vec<UiGestureEvent>) {
        let mut lifted = Vec::new();
        self.contacts.retain(|contact| {
            let held = is_held(samples, contact.pointer);
            if !held {
                lifted.push(*contact);
            }
            held
        });
        for contact in lifted {
            if contact.role != ContactRole::Undecided || length(contact.travel()) > TAP_SLOP {
                continue;
            }
            // A cancelled contact taps nothing.
            let Some(pos) = find_sample(samples, contact.pointer)
                .filter(|sample| !sample.canceled)
                .and_then(|sample| sample.position)
            else {
                continue;
            };
            if !env.release_lands(contact.node, pos) || !env.accepts_input(contact.node) {
                continue;
            }
            events.push(UiGestureEvent::Tap {
                node: contact.node,
                disclosure: contact.disclosure,
                facts: contact.resting_facts(UiPointerButton::Primary),
            });
        }
    }
}

/// Shared multi-surface gesture recognizer owned by `acacia-input`.
#[derive(Default)]
pub struct GestureRecognizer {
    surfaces: HashMap<u64, SurfaceGestures>,
    gameplay: HashMap<u64, GameplayGestureFrame>,
    gameplay_prev_pos: HashMap<(u64, u64), [f32; 2]>,
}

impl GestureRecognizer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Recognizes UI gestures for one canvas via the shared recognizer.
    pub fn recognize_ui(
        &mut self,
        canvas_key: u64,
        pointers: &[UiInputPointerFrame],
        contacts: &[UiGestureContactInput],
        env: &dyn UiGestureEnv,
    ) -> UiGestureOutput {
        let samples: Vec<PointerSample> = pointers
            .iter()
            .map(|p| PointerSample {
                pointer: p.pointer.value(),
                pointer_type: p.pointer_type,
                position: (!p.away).then_some(p.position),
                delta: p.delta,
                any_held: p.any_held,
                canceled: p.cancel.is_some(),
                buttons: p.buttons,
                pressure: p.pressure,
                click_count: p.click_count,
            })
            .collect();
        self.surfaces
            .entry(canvas_key)
            .or_default()
            .recognize(&samples, contacts, &PortEnv(env))
    }

    pub fn release_to_drag(&mut self, canvas_key: u64, pointer: UiPointerId) {
        if let Some(surface) = self.surfaces.get_mut(&canvas_key) {
            surface.commit(pointer.value(), ContactRole::Spent);
        }
    }

    pub fn forget_nodes(&mut self, canvas_key: u64, nodes: &[u32]) {
        if let Some(surface) = self.surfaces.get_mut(&canvas_key) {
            surface.forget_nodes(nodes);
        }
    }

    pub fn clear_surface(&mut self, surface_key: u64) {
        self.surfaces.remove(&surface_key);
    }

    /// Recognizes gameplay pan/pinch/tap gestures from one window's direct pointers.
    pub fn recognize_gameplay(&mut self, window: u64, scale_factor: f32, pointers: &[FeedPointer]) {
        let scale = scale_factor.max(0.0001);
        let surface_key = gameplay_surface_key(window);
        let mut samples = Vec::new();
        let mut new_contacts = Vec::new();

        for pointer in pointers {
            if !matches!(pointer.kind, FeedPointerKind::Touch | FeedPointerKind::Pen) {
                continue;
            }
            let pointer_type = match pointer.kind {
                FeedPointerKind::Touch => UiPointerType::Touch,
                FeedPointerKind::Pen => UiPointerType::Pen,
                _ => UiPointerType::Mouse,
            };
            let pos = [pointer.sample.position[0] / scale, pointer.sample.position[1] / scale];
            let held = pointer.sample.buttons_mask != 0;
            let down = pointer.transitions.iter().any(|t| t.pressed);
            let prev = self.gameplay_prev_pos.get(&(window, pointer.id)).copied().unwrap_or([
                pointer.frame_start.position[0] / scale,
                pointer.frame_start.position[1] / scale,
            ]);
            let delta = [pos[0] - prev[0], pos[1] - prev[1]];
            if held {
                self.gameplay_prev_pos.insert((window, pointer.id), pos);
            } else {
                self.gameplay_prev_pos.remove(&(window, pointer.id));
            }
            if down {
                new_contacts.push(UiGestureContactInput {
                    pointer: UiPointerId::new(pointer.id),
                    pointer_type,
                    node: 0,
                    position: pos,
                    buttons: ui_buttons_from_mask(pointer.sample.buttons_mask),
                    pressure: ui_pressure(pointer.sample.pressure),
                    click_count: 1,
                    down: true,
                    held,
                    disclosure: false,
                    spent_by_drag: false,
                    can_pan_x: true,
                    can_pan_y: true,
                    can_pinch: true,
                });
            }
            samples.push(PointerSample {
                pointer: pointer.id,
                pointer_type,
                position: (!pointer.sample.outside).then_some(pos),
                delta,
                any_held: held,
                canceled: !held && pointer.transitions.iter().any(|edge| edge.canceled),
                buttons: ui_buttons_from_mask(pointer.sample.buttons_mask),
                pressure: ui_pressure(pointer.sample.pressure),
                click_count: 1,
            });
        }

        let output = self
            .surfaces
            .entry(surface_key)
            .or_default()
            .recognize(&samples, &new_contacts, &GameplayEnv);

        let mut frame = GameplayGestureFrame::default();
        for event in output.events {
            match event {
                UiGestureEvent::Tap { facts, .. } => {
                    frame.taps.push(GameplayTap {
                        pointer: facts.pointer.value(),
                        position: [facts.window_x, facts.window_y],
                    });
                }
                UiGestureEvent::Pan { phase, facts, .. } => {
                    frame.pans.push(GameplayPan {
                        phase: phase.into(),
                        pointer: facts.pointer.value(),
                        position: [facts.window_x, facts.window_y],
                        delta: [facts.delta_x, facts.delta_y],
                    });
                }
                UiGestureEvent::Pinch {
                    phase, pointers, pinch, ..
                } => {
                    frame.pinches.push(GameplayPinch {
                        phase: phase.into(),
                        pointers: pointers.map(UiPointerId::value),
                        center: [pinch.center_x, pinch.center_y],
                        scale: pinch.scale,
                        rotation_radians: pinch.rotation_radians,
                    });
                }
            }
        }
        self.gameplay.insert(window, frame);
    }

    pub fn gameplay_frame(&self, window: u64) -> Option<&GameplayGestureFrame> {
        self.gameplay.get(&window)
    }
}

impl From<UiEventPhase> for GesturePhase {
    fn from(phase: UiEventPhase) -> Self {
        match phase {
            UiEventPhase::Start => GesturePhase::Started,
            UiEventPhase::Update => GesturePhase::Updated,
            UiEventPhase::End => GesturePhase::Ended,
            UiEventPhase::Cancel => GesturePhase::Canceled,
        }
    }
}

fn gameplay_surface_key(window: u64) -> u64 {
    window ^ 0x4741_4D45_504C_4159
}

/// Port implementation backed by the shared [`GestureRecognizer`].
#[derive(Clone, Default)]
pub struct SharedUiGesturePort {
    recognizer: Arc<Mutex<GestureRecognizer>>,
}

impl SharedUiGesturePort {
    pub fn new(recognizer: Arc<Mutex<GestureRecognizer>>) -> Self {
        Self { recognizer }
    }
}

impl UiGesturePort for SharedUiGesturePort {
    fn recognize(
        &mut self,
        canvas_key: u64,
        pointers: &[UiInputPointerFrame],
        contacts: &[UiGestureContactInput],
        env: &dyn UiGestureEnv,
    ) -> UiGestureOutput {
        self.recognizer
            .lock()
            .expect("gesture recognizer lock")
            .recognize_ui(canvas_key, pointers, contacts, env)
    }

    fn release_to_drag(&mut self, canvas_key: u64, pointer: UiPointerId) {
        self.recognizer
            .lock()
            .expect("gesture recognizer lock")
            .release_to_drag(canvas_key, pointer);
    }

    fn forget_nodes(&mut self, canvas_key: u64, nodes: &[u32]) {
        self.recognizer
            .lock()
            .expect("gesture recognizer lock")
            .forget_nodes(canvas_key, nodes);
    }

    fn clear_canvas(&mut self, canvas_key: u64) {
        self.recognizer
            .lock()
            .expect("gesture recognizer lock")
            .clear_surface(canvas_key);
    }
}

fn ui_buttons_from_mask(mask: u8) -> UiPointerButtons {
    let allowed = UiPointerButtons::PRIMARY
        .with(UiPointerButtons::SECONDARY)
        .with(UiPointerButtons::AUXILIARY)
        .with(UiPointerButtons::BACK)
        .with(UiPointerButtons::FORWARD)
        .bits();
    UiPointerButtons::from_bits(u32::from(mask) & allowed).unwrap_or(UiPointerButtons::EMPTY)
}

fn ui_pressure(value: f32) -> UiUnitScalar {
    if value.is_finite() {
        UiUnitScalar::new(value.clamp(0.0, 1.0)).unwrap_or(UiUnitScalar::ZERO)
    } else {
        UiUnitScalar::ZERO
    }
}

fn find_sample(samples: &[PointerSample], pointer: u64) -> Option<PointerSample> {
    samples.iter().find(|s| s.pointer == pointer).copied()
}

fn is_held(samples: &[PointerSample], pointer: u64) -> bool {
    find_sample(samples, pointer).is_some_and(|s| s.any_held)
}

fn is_canceled(samples: &[PointerSample], pointer: u64) -> bool {
    find_sample(samples, pointer).is_some_and(|s| s.canceled)
}

fn pair_geometry(first: Contact, second: Contact) -> (f32, f32, [f32; 2]) {
    let span = [
        second.position[0] - first.position[0],
        second.position[1] - first.position[1],
    ];
    let center = [
        (first.position[0] + second.position[0]) * 0.5,
        (first.position[1] + second.position[1]) * 0.5,
    ];
    (length(span), span[1].atan2(span[0]), center)
}

fn length(span: [f32; 2]) -> f32 {
    span[0].hypot(span[1])
}

#[cfg(test)]
#[path = "tests/gesture/mod.rs"]
mod tests;
