//! Shared direct-pointer gesture recognition (tap, pan, pinch) for gameplay and UI.
//!
//! One recognizer owns contact tracking, pan-slop/pinch-slop/tap-slop rules, and
//! axis/pinch policy arbitration. Gameplay windows feed direct pointers through
//! [`GestureRecognizer::recognize_gameplay`], and UI canvases execute the same
//! state machine through [`GestureRecognizer::recognize_surface`].

use acacia_core::Vector2;
use acacia_input_core::PointerId;
use acacia_input_core::window_feed::{FeedPointer, FeedPointerKind};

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
#[non_exhaustive]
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

/// One pointer's per-step state passed into [`GestureRecognizer::recognize_surface`].
#[derive(Clone, Copy, Debug)]
pub struct SurfacePointerSample {
    pub pointer: u64,
    pub position: Option<[f32; 2]>,
    pub delta: [f32; 2],
    pub any_held: bool,
    /// The platform cancelled the contact's press this step.
    pub canceled: bool,
    pub click_count: u32,
}

/// Newly pressed direct contact handed to [`GestureRecognizer::recognize_surface`].
#[derive(Clone, Copy, Debug)]
pub struct SurfaceContact {
    pub pointer: u64,
    pub kind: FeedPointerKind,
    pub node: u32,
    pub position: [f32; 2],
    pub click_count: u32,
    pub down: bool,
    pub disclosure: bool,
    pub spent_by_drag: bool,
    pub permissions: GesturePermissions,
}

/// Surface tree callbacks used during gesture recognition without coupling
/// `acacia-input` to UI DOM internals.
pub trait SurfaceEnv {
    fn accepts_input(&self, node: u32) -> bool;
    fn common_ancestor(&self, a: u32, b: u32) -> u32;
    fn release_lands(&self, node: u32, position: [f32; 2]) -> bool;
}

/// Recognized surface tap metadata.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceTap {
    pub node: u32,
    pub disclosure: bool,
    pub pointer: u64,
    pub kind: FeedPointerKind,
    pub position: [f32; 2],
    pub click_count: u32,
}

/// Gesture event emitted by [`GestureRecognizer::recognize_surface`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SurfaceGestureEvent {
    PinchStarted { pointers: [u64; 2] },
    PanStarted { pointer: u64 },
    Tap(SurfaceTap),
}

/// Pan scroll feed back into UI scroll boxes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum SurfacePanned {
    #[default]
    Nothing,
    Moved(u32, [f32; 2]),
    Lifted,
    Resting,
}

/// Recognized gestures and pan scroll outcome for one frame of one surface.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SurfaceGestureOutput {
    pub events: Vec<SurfaceGestureEvent>,
    pub panned: SurfacePanned,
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
    kind: FeedPointerKind,
    node: u32,
    origin: [f32; 2],
    position: [f32; 2],
    click_count: u32,
    disclosure: bool,
    permissions: GesturePermissions,
    role: ContactRole,
}

impl Contact {
    fn travel(self) -> [f32; 2] {
        [self.position[0] - self.origin[0], self.position[1] - self.origin[1]]
    }
}

#[derive(Clone, Copy, Debug)]
struct PanState {
    pointer: u64,
    node: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct PinchMetrics {
    center: Vector2,
    scale: f32,
    rotation_radians: f32,
}

impl PinchMetrics {
    fn identity(center: [f32; 2]) -> Self {
        Self {
            center: Vector2::new(center[0], center[1]),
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
    Tap(SurfaceTap),
}

/// Pan gesture sample emitted when a direct pointer pans across a window.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct PanGesture {
    pub phase: GesturePhase,
    pub pointer: PointerId,
    pub position: Vector2,
    pub delta: Vector2,
}

/// Pinch gesture sample emitted when two direct pointers pinch or rotate.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct PinchGesture {
    pub phase: GesturePhase,
    pub first_pointer: PointerId,
    pub second_pointer: PointerId,
    pub center: Vector2,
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
        samples: &[SurfacePointerSample],
        new_contacts: &[SurfaceContact],
        env: &dyn SurfaceEnv,
    ) -> (Vec<SurfaceEvent>, SurfacePanned) {
        for input in new_contacts {
            if input.spent_by_drag {
                self.commit(input.pointer, ContactRole::Spent);
            }
            if matches!(input.kind, FeedPointerKind::Mouse | FeedPointerKind::Ray) || !input.down {
                continue;
            }
            self.contacts.retain(|contact| contact.pointer != input.pointer);
            self.contacts.push(Contact {
                pointer: input.pointer,
                kind: input.kind,
                node: input.node,
                origin: input.position,
                position: input.position,
                click_count: input.click_count.max(1),
                disclosure: input.disclosure,
                permissions: input.permissions,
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
                contact.click_count = sample.click_count.max(1);
            }
        }

        let mut events = Vec::new();
        self.update_pinch(samples, env, &mut events);
        let panned = self.update_pan(samples, env, &mut events);
        self.close_contacts(samples, env, &mut events);
        (events, panned)
    }

    fn update_pinch(&mut self, samples: &[SurfacePointerSample], env: &dyn SurfaceEnv, events: &mut Vec<SurfaceEvent>) {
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
                first_pointer: PointerId(pinch.pointers[0]),
                second_pointer: PointerId(pinch.pointers[1]),
                center: reported.center,
                scale: reported.scale,
                rotation_radians: reported.rotation_radians,
            }));
            return;
        }
        let reported = PinchMetrics {
            center: Vector2::new(center[0], center[1]),
            scale: (distance / pinch.start_distance).max(f32::MIN_POSITIVE),
            rotation_radians: angle - pinch.start_angle,
        };
        if reported == pinch.reported {
            return;
        }
        self.pinch = Some(PinchState { reported, ..pinch });
        events.push(SurfaceEvent::Pinch(PinchGesture {
            phase: GesturePhase::Updated,
            first_pointer: PointerId(pinch.pointers[0]),
            second_pointer: PointerId(pinch.pointers[1]),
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
                first_pointer: PointerId(pinch.pointers[0]),
                second_pointer: PointerId(pinch.pointers[1]),
                center: pinch.reported.center,
                scale: pinch.reported.scale,
                rotation_radians: pinch.reported.rotation_radians,
            }));
        }
    }

    fn update_pan(
        &mut self,
        samples: &[SurfacePointerSample],
        env: &dyn SurfaceEnv,
        events: &mut Vec<SurfaceEvent>,
    ) -> SurfacePanned {
        let Some(pan) = self.pan else {
            self.start_pan(env, events);
            return SurfacePanned::Nothing;
        };
        if !env.accepts_input(pan.node) {
            self.finish_pan(GesturePhase::Canceled, events);
            return SurfacePanned::Nothing;
        }
        if is_canceled(samples, pan.pointer) {
            // A cancelled contact never let go, so nothing flings.
            self.finish_pan(GesturePhase::Canceled, events);
            return SurfacePanned::Nothing;
        }
        let held = self.contact(pan.pointer).filter(|_| is_held(samples, pan.pointer));
        let (Some(contact), Some(sample)) = (held, find_sample(samples, pan.pointer)) else {
            self.finish_pan(GesturePhase::Ended, events);
            return SurfacePanned::Lifted;
        };
        let delta = contact.permissions.permitted(sample.delta);
        if delta == [0.0, 0.0] {
            return SurfacePanned::Resting;
        }
        let pos = sample.position.unwrap_or([0.0, 0.0]);
        events.push(SurfaceEvent::Pan(PanGesture {
            phase: GesturePhase::Updated,
            pointer: PointerId(sample.pointer),
            position: Vector2::new(pos[0], pos[1]),
            delta: Vector2::new(delta[0], delta[1]),
        }));
        SurfacePanned::Moved(pan.node, delta)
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
            pointer: PointerId(contact.pointer),
            position: Vector2::new(contact.position[0], contact.position[1]),
            delta: Vector2::ZERO,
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
            pointer: PointerId(contact.pointer),
            position: Vector2::new(contact.position[0], contact.position[1]),
            delta: Vector2::ZERO,
        }));
    }

    fn close_contacts(
        &mut self,
        samples: &[SurfacePointerSample],
        env: &dyn SurfaceEnv,
        events: &mut Vec<SurfaceEvent>,
    ) {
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
            events.push(SurfaceEvent::Tap(SurfaceTap {
                node: contact.node,
                disclosure: contact.disclosure,
                pointer: contact.pointer,
                kind: contact.kind,
                position: contact.position,
                click_count: contact.click_count.max(1),
            }));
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

    /// Recognizes surface gestures (pan/pinch start cancellation and tap) for one UI canvas.
    pub fn recognize_surface(
        &mut self,
        surface_key: u64,
        samples: &[SurfacePointerSample],
        contacts: &[SurfaceContact],
        env: &dyn SurfaceEnv,
    ) -> SurfaceGestureOutput {
        let (raw_events, panned) = self
            .surfaces
            .entry(surface_key)
            .or_default()
            .recognize(samples, contacts, env);
        let mut events = Vec::new();
        for event in raw_events {
            match event {
                SurfaceEvent::Pan(pan) if pan.phase == GesturePhase::Started => {
                    events.push(SurfaceGestureEvent::PanStarted { pointer: pan.pointer.0 });
                }
                SurfaceEvent::Pinch(pinch) if pinch.phase == GesturePhase::Started => {
                    events.push(SurfaceGestureEvent::PinchStarted {
                        pointers: [pinch.first_pointer.0, pinch.second_pointer.0],
                    });
                }
                SurfaceEvent::Tap(tap) => {
                    events.push(SurfaceGestureEvent::Tap(tap));
                }
                SurfaceEvent::Pan(_) | SurfaceEvent::Pinch(_) => {}
            }
        }
        SurfaceGestureOutput { events, panned }
    }

    pub fn release_to_drag(&mut self, surface_key: u64, pointer: u64) {
        if let Some(surface) = self.surfaces.get_mut(&surface_key) {
            surface.commit(pointer, ContactRole::Spent);
        }
    }

    pub fn forget_nodes(&mut self, surface_key: u64, nodes: &[u32]) {
        if let Some(surface) = self.surfaces.get_mut(&surface_key) {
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
                new_contacts.push(SurfaceContact {
                    pointer: pointer.id,
                    kind: pointer.kind,
                    node: 0,
                    position: pos,
                    click_count: 1,
                    down: true,
                    disclosure: false,
                    spent_by_drag: false,
                    permissions: GesturePermissions::ALL,
                });
            }
            samples.push(SurfacePointerSample {
                pointer: pointer.id,
                position: (!pointer.sample.outside).then_some(pos),
                delta,
                any_held: held,
                canceled: !held && pointer.transitions.iter().any(|edge| edge.canceled),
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
                SurfaceEvent::Tap(tap) => {
                    frame.taps.push(GameplayTap {
                        pointer: tap.pointer,
                        position: tap.position,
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

fn find_sample(samples: &[SurfacePointerSample], pointer: u64) -> Option<SurfacePointerSample> {
    samples.iter().find(|s| s.pointer == pointer).copied()
}

fn is_held(samples: &[SurfacePointerSample], pointer: u64) -> bool {
    find_sample(samples, pointer).is_some_and(|s| s.any_held)
}

fn is_canceled(samples: &[SurfacePointerSample], pointer: u64) -> bool {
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
