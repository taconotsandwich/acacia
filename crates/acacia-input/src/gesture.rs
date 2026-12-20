//! Shared direct-pointer gesture recognition (tap, pan, pinch) for gameplay and UI.
//!
//! One recognizer owns contact tracking, drag-slop/pan-slop/pinch-slop rules, and
//! axis/pinch policy arbitration. Gameplay windows feed direct pointers through
//! [`GestureRecognizer::recognize_gameplay`], and UI canvases execute the same
//! state machine through [`SharedUIGesturePort`] implementing [`UIGesturePort`].

use std::sync::{Arc, Mutex};

use acacia_input_core::window_feed::{FeedPointer, FeedPointerKind};
use acacia_ui_api::abi::UIUnitScalar;
use acacia_ui_api::ids::UIPointerId;
use acacia_ui_api::input::{UIPointerButton, UIPointerButtons, UIPointerFacts, UIPointerType};
use acacia_ui_api::input_port::{
    UIGestureContactInput, UIGestureEnv, UIGestureEvent, UIGestureOutput, UIGesturePort, UIInputPointerFrame, UIPanned,
};
use glam::Vec2;

use crate::hash::HashMap;

/// Maximum pointer travel (in logical pixels) allowed for a tap.
pub const TAP_SLOP: f32 = 8.0;
/// Minimum permitted travel (in logical pixels) required to open a pan.
pub const PAN_SLOP: f32 = 8.0;
/// Minimum pair separation change (in logical pixels) required to open a pinch.
pub const PINCH_SLOP: f32 = 8.0;
/// Minimum pair rotation change (in radians, ~5 degrees) required to open a pinch.
pub const PINCH_ROTATION_SLOP: f32 = 0.087;

/// Phase of a direct-pointer gesture transition.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GesturePhase {
    Started = 0,
    Updated = 1,
    Ended = 2,
    Canceled = 3,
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
    pointer_type: UIPointerType,
    node: u32,
    origin: [f32; 2],
    position: [f32; 2],
    buttons: UIPointerButtons,
    pressure: UIUnitScalar,
    click_count: u32,
    disclosure: bool,
    permissions: GesturePermissions,
    role: ContactRole,
}

impl Contact {
    fn travel(self) -> [f32; 2] {
        [self.position[0] - self.origin[0], self.position[1] - self.origin[1]]
    }

    fn resting_facts(self, button: UIPointerButton) -> UIPointerFacts {
        UIPointerFacts {
            pointer: UIPointerId::new(self.pointer),
            pointer_type: self.pointer_type,
            button,
            buttons: UIPointerButtons::EMPTY,
            window_x: self.position[0],
            window_y: self.position[1],
            delta_x: 0.0,
            delta_y: 0.0,
            pressure: UIUnitScalar::ZERO,
            click_count: self.click_count.max(1),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct PanState {
    pointer: u64,
    node: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct PinchMetrics {
    center: Vec2,
    scale: f32,
    rotation_radians: f32,
}

impl PinchMetrics {
    fn identity(center: [f32; 2]) -> Self {
        Self {
            center: Vec2::new(center[0], center[1]),
            scale: 1.0,
            rotation_radians: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct PinchState {
    pointers: [u64; 2],
    node: u32,
    start_distance: f32,
    start_angle: f32,
    active: bool,
    reported: PinchMetrics,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum SurfaceEvent {
    Pinch(PinchGesture),
    Pan(PanGesture),
    Tap {
        node: u32,
        disclosure: bool,
        facts: UIPointerFacts,
    },
}

#[derive(Clone, Copy, Debug)]
struct PointerSample {
    pointer: u64,
    position: Option<[f32; 2]>,
    delta: [f32; 2],
    any_held: bool,
    /// The platform cancelled the contact's press this step.
    canceled: bool,
    buttons: UIPointerButtons,
    pressure: UIUnitScalar,
    click_count: u32,
}

/// Pan gesture sample emitted when a direct pointer pans across a window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PanGesture {
    pub phase: GesturePhase,
    pub pointer: u64,
    pub position: Vec2,
    pub delta: Vec2,
}

/// Pinch gesture sample emitted when two direct pointers pinch or rotate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PinchGesture {
    pub phase: GesturePhase,
    pub first_pointer: u64,
    pub second_pointer: u64,
    pub center: Vec2,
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
    pub pans: Vec<PanGesture>,
    pub pinches: Vec<PinchGesture>,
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

struct PortEnv<'a>(&'a dyn UIGestureEnv);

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
        new_contacts: &[UIGestureContactInput],
        env: &dyn SurfaceEnv,
    ) -> (Vec<SurfaceEvent>, UIPanned) {
        for input in new_contacts {
            let ptr = input.pointer.value();
            if input.spent_by_drag {
                self.commit(ptr, ContactRole::Spent);
            }
            if matches!(input.pointer_type, UIPointerType::Mouse | UIPointerType::Ray) || !input.down {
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
        (events, panned)
    }

    fn update_pinch(&mut self, samples: &[PointerSample], env: &dyn SurfaceEnv, events: &mut Vec<SurfaceEvent>) {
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
                GesturePhase::Ended
            } else {
                GesturePhase::Canceled
            };
            self.finish_pinch(phase, events);
            return;
        };
        if !env.accepts_input(pinch.node) {
            self.finish_pinch(GesturePhase::Canceled, events);
            return;
        }
        let (distance, angle, center) = pair_geometry(first, second);
        if !pinch.active {
            if (distance - pinch.start_distance).abs() <= PINCH_SLOP
                && (angle - pinch.start_angle).abs() <= PINCH_ROTATION_SLOP
            {
                return;
            }
            let reported = PinchMetrics::identity(center);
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
                self.finish_pan(GesturePhase::Canceled, events);
            }
            events.push(SurfaceEvent::Pinch(PinchGesture {
                phase: GesturePhase::Started,
                first_pointer: pinch.pointers[0],
                second_pointer: pinch.pointers[1],
                center: reported.center,
                scale: reported.scale,
                rotation_radians: reported.rotation_radians,
            }));
            return;
        }
        let reported = PinchMetrics {
            center: Vec2::new(center[0], center[1]),
            scale: (distance / pinch.start_distance).max(f32::MIN_POSITIVE),
            rotation_radians: angle - pinch.start_angle,
        };
        if reported == pinch.reported {
            return;
        }
        self.pinch = Some(PinchState { reported, ..pinch });
        events.push(SurfaceEvent::Pinch(PinchGesture {
            phase: GesturePhase::Updated,
            first_pointer: pinch.pointers[0],
            second_pointer: pinch.pointers[1],
            center: reported.center,
            scale: reported.scale,
            rotation_radians: reported.rotation_radians,
        }));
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
            reported: PinchMetrics::identity(center),
        });
    }

    fn finish_pinch(&mut self, phase: GesturePhase, events: &mut Vec<SurfaceEvent>) {
        let Some(pinch) = self.pinch.take() else {
            return;
        };
        for pointer in pinch.pointers {
            self.commit(pointer, ContactRole::Spent);
        }
        if pinch.active {
            events.push(SurfaceEvent::Pinch(PinchGesture {
                phase,
                first_pointer: pinch.pointers[0],
                second_pointer: pinch.pointers[1],
                center: pinch.reported.center,
                scale: pinch.reported.scale,
                rotation_radians: pinch.reported.rotation_radians,
            }));
        }
    }

    fn update_pan(
        &mut self,
        samples: &[PointerSample],
        env: &dyn SurfaceEnv,
        events: &mut Vec<SurfaceEvent>,
    ) -> UIPanned {
        let Some(pan) = self.pan else {
            self.start_pan(env, events);
            return UIPanned::Nothing;
        };
        if !env.accepts_input(pan.node) {
            self.finish_pan(GesturePhase::Canceled, events);
            return UIPanned::Nothing;
        }
        if is_canceled(samples, pan.pointer) {
            // A cancelled contact never let go, so nothing flings.
            self.finish_pan(GesturePhase::Canceled, events);
            return UIPanned::Nothing;
        }
        let held = self.contact(pan.pointer).filter(|_| is_held(samples, pan.pointer));
        let (Some(contact), Some(sample)) = (held, find_sample(samples, pan.pointer)) else {
            self.finish_pan(GesturePhase::Ended, events);
            return UIPanned::Lifted;
        };
        let delta = contact.permissions.permitted(sample.delta);
        if delta == [0.0, 0.0] {
            return UIPanned::Resting;
        }
        let pos = sample.position.unwrap_or([0.0, 0.0]);
        events.push(SurfaceEvent::Pan(PanGesture {
            phase: GesturePhase::Updated,
            pointer: sample.pointer,
            position: Vec2::new(pos[0], pos[1]),
            delta: Vec2::new(delta[0], delta[1]),
        }));
        UIPanned::Moved(pan.node, delta)
    }

    fn start_pan(&mut self, env: &dyn SurfaceEnv, events: &mut Vec<SurfaceEvent>) {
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
        events.push(SurfaceEvent::Pan(PanGesture {
            phase: GesturePhase::Started,
            pointer: contact.pointer,
            position: Vec2::new(contact.position[0], contact.position[1]),
            delta: Vec2::ZERO,
        }));
    }

    fn finish_pan(&mut self, phase: GesturePhase, events: &mut Vec<SurfaceEvent>) {
        let Some(pan) = self.pan.take() else {
            return;
        };
        self.commit(pan.pointer, ContactRole::Spent);
        let Some(contact) = self.contact(pan.pointer) else {
            return;
        };
        events.push(SurfaceEvent::Pan(PanGesture {
            phase,
            pointer: contact.pointer,
            position: Vec2::new(contact.position[0], contact.position[1]),
            delta: Vec2::ZERO,
        }));
    }

    fn close_contacts(&mut self, samples: &[PointerSample], env: &dyn SurfaceEnv, events: &mut Vec<SurfaceEvent>) {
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
            events.push(SurfaceEvent::Tap {
                node: contact.node,
                disclosure: contact.disclosure,
                facts: contact.resting_facts(UIPointerButton::Primary),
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
        pointers: &[UIInputPointerFrame],
        contacts: &[UIGestureContactInput],
        env: &dyn UIGestureEnv,
    ) -> UIGestureOutput {
        let samples: Vec<PointerSample> = pointers
            .iter()
            .map(|p| PointerSample {
                pointer: p.pointer.value(),
                position: (!p.away).then_some(p.position),
                delta: p.delta,
                any_held: p.any_held,
                canceled: p.cancel.is_some(),
                buttons: p.buttons,
                pressure: p.pressure,
                click_count: p.click_count,
            })
            .collect();
        let (raw_events, panned) =
            self.surfaces
                .entry(canvas_key)
                .or_default()
                .recognize(&samples, contacts, &PortEnv(env));
        let mut events = Vec::new();
        for event in raw_events {
            match event {
                SurfaceEvent::Pan(pan) if pan.phase == GesturePhase::Started => {
                    events.push(UIGestureEvent::PanStarted {
                        pointer: UIPointerId::new(pan.pointer),
                    });
                }
                SurfaceEvent::Pinch(pinch) if pinch.phase == GesturePhase::Started => {
                    events.push(UIGestureEvent::PinchStarted {
                        pointers: [
                            UIPointerId::new(pinch.first_pointer),
                            UIPointerId::new(pinch.second_pointer),
                        ],
                    });
                }
                SurfaceEvent::Tap {
                    node,
                    disclosure,
                    facts,
                } => {
                    events.push(UIGestureEvent::Tap {
                        node,
                        disclosure,
                        facts,
                    });
                }
                SurfaceEvent::Pan(_) | SurfaceEvent::Pinch(_) => {}
            }
        }
        UIGestureOutput { events, panned }
    }

    pub fn release_to_drag(&mut self, canvas_key: u64, pointer: UIPointerId) {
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
                FeedPointerKind::Touch => UIPointerType::Touch,
                FeedPointerKind::Pen => UIPointerType::Pen,
                _ => UIPointerType::Mouse,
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
                new_contacts.push(UIGestureContactInput {
                    pointer: UIPointerId::new(pointer.id),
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
                position: (!pointer.sample.outside).then_some(pos),
                delta,
                any_held: held,
                canceled: !held && pointer.transitions.iter().any(|edge| edge.canceled),
                buttons: ui_buttons_from_mask(pointer.sample.buttons_mask),
                pressure: ui_pressure(pointer.sample.pressure),
                click_count: 1,
            });
        }

        let (raw_events, _) =
            self.surfaces
                .entry(surface_key)
                .or_default()
                .recognize(&samples, &new_contacts, &GameplayEnv);

        let mut frame = GameplayGestureFrame::default();
        for event in raw_events {
            match event {
                SurfaceEvent::Tap { facts, .. } => {
                    frame.taps.push(GameplayTap {
                        pointer: facts.pointer.value(),
                        position: [facts.window_x, facts.window_y],
                    });
                }
                SurfaceEvent::Pan(pan) => frame.pans.push(pan),
                SurfaceEvent::Pinch(pinch) => frame.pinches.push(pinch),
            }
        }
        self.gameplay.insert(window, frame);
    }

    pub fn gameplay_frame(&self, window: u64) -> Option<&GameplayGestureFrame> {
        self.gameplay.get(&window)
    }
}

fn gameplay_surface_key(window: u64) -> u64 {
    window ^ 0x4741_4D45_504C_4159
}

/// Port implementation backed by the shared [`GestureRecognizer`].
#[derive(Clone, Default)]
pub struct SharedUIGesturePort {
    recognizer: Arc<Mutex<GestureRecognizer>>,
}

impl SharedUIGesturePort {
    pub fn new(recognizer: Arc<Mutex<GestureRecognizer>>) -> Self {
        Self { recognizer }
    }
}

impl UIGesturePort for SharedUIGesturePort {
    fn recognize(
        &mut self,
        canvas_key: u64,
        pointers: &[UIInputPointerFrame],
        contacts: &[UIGestureContactInput],
        env: &dyn UIGestureEnv,
    ) -> UIGestureOutput {
        self.recognizer
            .lock()
            .expect("gesture recognizer lock")
            .recognize_ui(canvas_key, pointers, contacts, env)
    }

    fn release_to_drag(&mut self, canvas_key: u64, pointer: UIPointerId) {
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

fn ui_buttons_from_mask(mask: u8) -> UIPointerButtons {
    let allowed = UIPointerButtons::PRIMARY
        .with(UIPointerButtons::SECONDARY)
        .with(UIPointerButtons::AUXILIARY)
        .with(UIPointerButtons::BACK)
        .with(UIPointerButtons::FORWARD)
        .bits();
    UIPointerButtons::from_bits(u32::from(mask) & allowed).unwrap_or(UIPointerButtons::EMPTY)
}

fn ui_pressure(value: f32) -> UIUnitScalar {
    if value.is_finite() {
        UIUnitScalar::new(value.clamp(0.0, 1.0)).unwrap_or(UIUnitScalar::ZERO)
    } else {
        UIUnitScalar::ZERO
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
