use std::collections::VecDeque;

use hashbrown::HashMap;

use acacia_app::{App, Plugin};
use acacia_ecs::{Event, Phase, Resource};

use crate::accessibility::{AccessibilityConfig, AccessibilityState};
use crate::config::InputConfig;
use crate::context::ContextStack;
use crate::control_path::{ActionId, ControlId, ControlPathInterner, DeviceId};
use crate::intent_log::IntentLog;
use crate::interaction::{Interaction, InteractionDescriptor};
use crate::mapping::{resolve_bindings_for_map_names, ActionMapSet};
use crate::provider::{InputProvider, InputProviderRegistry, RawInputEvent};
use crate::raw::RawDeviceState;
use crate::rebind::RebindState;
use crate::snapshot::{capture, inject, FrameInput};
use crate::types::{ActionPhase, ActionValue};

// ---------------------------------------------------------------------------
// Events
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct DeviceConnectedEvent {
    pub device_type: String,
    pub device_name: String,
}
impl Event for DeviceConnectedEvent {}

#[derive(Debug, Clone)]
pub struct DeviceDisconnectedEvent {
    pub device_type: String,
    pub device_name: String,
}
impl Event for DeviceDisconnectedEvent {}

#[derive(Debug, Clone)]
pub struct SchemeChangedEvent {
    pub old_scheme: Option<String>,
    pub new_scheme: String,
}
impl Event for SchemeChangedEvent {}

#[derive(Debug, Clone)]
pub struct ActionEvent {
    pub action_id: ActionId,
    pub phase: ActionPhase,
    pub value: ActionValue,
    pub timestamp: f64,
    pub frame: u64,
}
impl Event for ActionEvent {}

// ---------------------------------------------------------------------------
// InputResource
// ---------------------------------------------------------------------------

/// Capacity of the rolling frame snapshot history buffer.
const SNAPSHOT_HISTORY_CAPACITY: usize = 60;

pub struct InputResource {
    pub interner: ControlPathInterner,
    pub intent_log: IntentLog,
    pub raw_state: RawDeviceState,
    pub action_maps: ActionMapSet,
    pub context_stack: ContextStack,
    pub accessibility: AccessibilityState,
    pub rebind: RebindState,
    pub providers: InputProviderRegistry,
    pub frame: u64,
    pub time: f64,
    pub tick_rate: f64,
    pub prev_values: HashMap<ActionId, ActionValue>,
    pub injected_frame: Option<FrameInput>,
    /// Rolling history of the last `SNAPSHOT_HISTORY_CAPACITY` frame snapshots.
    /// The most recent snapshot is at the back.
    pub snapshot_history: VecDeque<FrameInput>,
    /// The currently active input scheme, e.g. "keyboard_mouse" or "gamepad".
    /// Updated automatically when `input_poll` detects a dominant device type.
    pub active_scheme: Option<String>,
    /// Pending scheme change events to be read by callers after each poll.
    pub pending_scheme_changes: Vec<SchemeChangedEvent>,
    /// Pending action events emitted during the current frame's binding resolution.
    pub pending_action_events: Vec<ActionEvent>,
    pub known_device_ids: hashbrown::HashSet<DeviceId>,
    pub pending_device_connected: Vec<DeviceConnectedEvent>,
    pub pending_device_disconnected: Vec<DeviceDisconnectedEvent>,
    pub last_rebind_status: Option<crate::rebind::RebindStatus>,
    pub simulate_touch: bool,
    pub interaction_states: HashMap<ActionId, (InteractionDescriptor, Box<dyn Interaction>)>,
    scratch: InputScratch,
}

impl Resource for InputResource {}

#[derive(Default)]
struct InputScratch {
    events: Vec<RawInputEvent>,
    synthetic_events: Vec<RawInputEvent>,
    current_device_ids: hashbrown::HashSet<DeviceId>,
    active_maps_owned: Vec<String>,
    active_action_ids: Vec<ActionId>,
    consume_all_action_ids: Vec<ActionId>,
    drive_desired_control_ids: Vec<ControlId>,
    drive_release_control_ids: Vec<ControlId>,
}

impl InputResource {
    pub fn new() -> Self {
        Self {
            interner: ControlPathInterner::new(),
            intent_log: IntentLog::new(120),
            raw_state: RawDeviceState::new(),
            action_maps: ActionMapSet::new(),
            context_stack: ContextStack::new(),
            accessibility: AccessibilityState::new(AccessibilityConfig::default()),
            rebind: RebindState::new(),
            providers: InputProviderRegistry::new(),
            frame: 0,
            time: 0.0,
            tick_rate: 1.0 / 60.0,
            prev_values: HashMap::new(),
            injected_frame: None,
            snapshot_history: VecDeque::with_capacity(SNAPSHOT_HISTORY_CAPACITY),
            active_scheme: None,
            pending_scheme_changes: Vec::new(),
            pending_action_events: Vec::new(),
            known_device_ids: hashbrown::HashSet::new(),
            pending_device_connected: Vec::new(),
            pending_device_disconnected: Vec::new(),
            last_rebind_status: None,
            simulate_touch: false,
            interaction_states: HashMap::new(),
            scratch: InputScratch::default(),
        }
    }

    pub fn with_config(config: &InputConfig) -> Result<Self, crate::config::InputConfigError> {
        let mut interner = ControlPathInterner::new();
        let (action_maps, accessibility_config, log_capacity) = config.build(&mut interner)?;
        Ok(Self {
            interner,
            intent_log: IntentLog::new(log_capacity),
            raw_state: RawDeviceState::new(),
            action_maps,
            context_stack: ContextStack::new(),
            accessibility: AccessibilityState::new(accessibility_config),
            rebind: RebindState::new(),
            providers: InputProviderRegistry::new(),
            frame: 0,
            time: 0.0,
            tick_rate: 1.0 / 60.0,
            prev_values: HashMap::new(),
            injected_frame: None,
            snapshot_history: VecDeque::with_capacity(SNAPSHOT_HISTORY_CAPACITY),
            active_scheme: None,
            pending_scheme_changes: Vec::new(),
            pending_action_events: Vec::new(),
            known_device_ids: hashbrown::HashSet::new(),
            pending_device_connected: Vec::new(),
            pending_device_disconnected: Vec::new(),
            last_rebind_status: None,
            simulate_touch: config.simulate_touch.unwrap_or(false),
            interaction_states: HashMap::new(),
            scratch: InputScratch::default(),
        })
    }

    /// Merge additional action maps (e.g. from an InputActionMapAsset) into this
    /// resource. The caller must have already called `config.build(&mut self.interner)`
    /// to get the `ActionMapSet` with interned IDs compatible with this resource.
    pub fn merge_maps(&mut self, map_set: ActionMapSet) {
        for (type_id, schema) in map_set.value_schemas {
            self.action_maps.value_schemas.insert(type_id, schema);
        }
        for (name, map) in map_set.maps {
            self.action_maps.maps.insert(name, map);
        }
        for scheme in map_set.schemes {
            if !self
                .action_maps
                .schemes
                .iter()
                .any(|s| s.name == scheme.name)
            {
                self.action_maps.schemes.push(scheme);
            }
        }
        if self.action_maps.active_scheme.is_none() {
            self.action_maps.active_scheme = map_set.active_scheme;
        }
    }

    /// Rebuild action maps, accessibility, and log capacity from an
    /// [`InputConfig`]. Preserves the current provider, frame counter, time,
    /// tick rate, and snapshot history.
    pub fn reload_config(
        &mut self,
        config: &InputConfig,
    ) -> Result<(), crate::config::InputConfigError> {
        let (action_maps, accessibility_config, log_capacity) = config.build(&mut self.interner)?;
        self.action_maps = action_maps;
        self.accessibility = AccessibilityState::new(accessibility_config);
        self.intent_log = IntentLog::new(log_capacity);
        self.prev_values.clear();
        Ok(())
    }

    pub fn set_provider(&mut self, provider: Box<dyn InputProvider>) {
        self.providers.replace_with(provider);
    }

    pub fn add_provider(&mut self, provider: Box<dyn InputProvider>) {
        self.providers.add(provider);
    }

    pub fn inject_frame_input(&mut self, frame_input: FrameInput) {
        self.injected_frame = Some(frame_input);
    }

    /// Drive the raw keyboard directly so that, for one frame, exactly `keys`
    /// are held — as if an external device reported them. This lets a headless
    /// host (e.g. the editor's play backend) act as a *virtual keyboard*: a
    /// script reading the normal `Keyboard.Current.IsPressed(..)` API receives
    /// input with no physical device or window, exercising the same code path a
    /// shipping build does (where winit feeds this same `raw_state`).
    ///
    /// `keys` are bare control names — `"Space"`, `"ArrowLeft"`, `"A"` — the same
    /// suffixes the real keyboard provider emits under `"Keyboard/<name>"`, so a
    /// script driven this way behaves identically to one driven by a real device.
    ///
    /// Each call clears the previous frame's press/release edges, then diffs
    /// `keys` against the currently-held set: newly listed keys register a press
    /// (down + held), keys no longer listed register a release (up), and keys
    /// held across both frames stay held with no spurious edge. Unlike
    /// [`inject_frame_input`](Self::inject_frame_input), this writes raw device
    /// state rather than the action intent log, so it needs no action map.
    pub fn drive_keyboard_held<S: AsRef<str>>(&mut self, keys: &[S]) {
        self.raw_state.keyboard.begin_frame();
        self.scratch.drive_desired_control_ids.clear();
        self.scratch.drive_desired_control_ids.extend(
            keys.iter()
                .map(|key| ControlId(self.interner.intern(&format!("Keyboard/{}", key.as_ref())))),
        );
        self.scratch.drive_release_control_ids.clear();
        self.scratch.drive_release_control_ids.extend(
            self.raw_state
                .keyboard
                .held
                .iter()
                .copied()
                .filter(|id| !self.scratch.drive_desired_control_ids.contains(id)),
        );
        for id in self.scratch.drive_release_control_ids.drain(..) {
            self.raw_state.keyboard.release(id);
        }
        for id in self.scratch.drive_desired_control_ids.drain(..) {
            if !self.raw_state.keyboard.held.contains(&id) {
                self.raw_state.keyboard.press(id);
            }
        }
    }

    /// Drive the raw mouse so that, for the next frame, the cursor is at
    /// `position` and exactly `buttons` are held — the pointer counterpart to
    /// [`drive_keyboard_held`](Self::drive_keyboard_held). `buttons` are bare
    /// control names under `Mouse/` (e.g. `"LeftButton"`, `"RightButton"`,
    /// `"MiddleButton"`); an empty slice releases all buttons. State persists
    /// until the next call, so a held button is repeated each frame and released
    /// by omitting it. Writes raw device state directly (no action map needed),
    /// so a script reading `Mouse/Position` / `Mouse/LeftButton` sees it with no
    /// window — the agent (or the editor's play viewport) *is* the pointer.
    pub fn drive_pointer<S: AsRef<str>>(&mut self, position: [f32; 2], buttons: &[S]) {
        let previous = self.raw_state.mouse.position;
        self.raw_state.mouse.begin_frame();
        self.raw_state.mouse.position = position;
        self.raw_state.mouse.delta = [position[0] - previous[0], position[1] - previous[1]];
        self.scratch.drive_desired_control_ids.clear();
        self.scratch.drive_desired_control_ids.extend(
            buttons.iter().map(|button| {
                ControlId(self.interner.intern(&format!("Mouse/{}", button.as_ref())))
            }),
        );
        self.scratch.drive_release_control_ids.clear();
        self.scratch.drive_release_control_ids.extend(
            self.raw_state
                .mouse
                .held
                .iter()
                .copied()
                .filter(|id| !self.scratch.drive_desired_control_ids.contains(id)),
        );
        for id in self.scratch.drive_release_control_ids.drain(..) {
            self.raw_state.mouse.release(id);
        }
        for id in self.scratch.drive_desired_control_ids.drain(..) {
            if !self.raw_state.mouse.held.contains(&id) {
                self.raw_state.mouse.press(id);
            }
        }
    }

    /// Returns the most recent frame snapshot, if any.
    pub fn last_snapshot(&self) -> Option<&FrameInput> {
        self.snapshot_history.back()
    }

    fn push_snapshot(&mut self, snapshot: FrameInput) {
        if self.snapshot_history.len() == SNAPSHOT_HISTORY_CAPACITY {
            self.snapshot_history.pop_front();
        }
        self.snapshot_history.push_back(snapshot);
    }
}

impl Default for InputResource {
    fn default() -> Self {
        Self::new()
    }
}

impl InputResource {
    /// Run one tick of the input pipeline: poll provider, update raw state,
    /// resolve bindings, enforce consume_all contexts, and capture a snapshot.
    ///
    /// This is the same logic as the `input_poll` system, extracted so that
    /// callers without an ECS scheduler (e.g. the editor) can drive the
    /// pipeline directly.
    pub fn poll_tick(&mut self) {
        // 1. Increment frame / time
        self.frame += 1;
        self.time += self.tick_rate;

        // Clear pending events from previous frame
        self.pending_scheme_changes.clear();
        self.pending_action_events.clear();

        // 2. Check for injected FrameInput -- bypass polling if present
        if let Some(mut frame_input) = self.injected_frame.take() {
            filter_valid_frame_input(&self.action_maps, &mut frame_input);
            inject(&frame_input, &mut self.intent_log);
            self.push_snapshot(frame_input);
            return;
        }

        // 3. Begin frame on raw state (clears per-frame sets)
        self.raw_state.begin_frame();

        // 4. Poll provider for new events
        self.scratch.events.clear();
        self.providers.poll(&mut self.scratch.events);
        self.scratch
            .events
            .retain(|event| validate_raw_event_value(&self.action_maps, event));
        for event in &mut self.scratch.events {
            event.value = self
                .action_maps
                .normalize_action_value(std::mem::take(&mut event.value));
        }

        if !self.scratch.events.is_empty() {
            tracing::debug!(
                "[input-diag] poll_tick frame={}: {} raw event(s)",
                self.frame,
                self.scratch.events.len()
            );
        }

        // 4.5. Detect device connect/disconnect
        self.pending_device_connected.clear();
        self.pending_device_disconnected.clear();
        self.scratch.current_device_ids.clear();
        self.scratch
            .current_device_ids
            .extend(self.providers.devices().iter().map(|d| d.id));
        for device in self.providers.devices() {
            if !self.known_device_ids.contains(&device.id) {
                self.pending_device_connected.push(DeviceConnectedEvent {
                    device_type: device.device_type.to_string(),
                    device_name: device.name.clone(),
                });
            }
        }
        for &old_id in &self.known_device_ids {
            if !self.scratch.current_device_ids.contains(&old_id) {
                self.pending_device_disconnected
                    .push(DeviceDisconnectedEvent {
                        device_type: "Unknown".to_string(),
                        device_name: String::new(),
                    });
            }
        }
        std::mem::swap(
            &mut self.known_device_ids,
            &mut self.scratch.current_device_ids,
        );

        // 4.7. Poll rebind state
        if self.rebind.is_active() {
            self.last_rebind_status = Some(self.rebind.poll(&self.scratch.events, self.time));
        } else {
            self.last_rebind_status = None;
        }

        // 4.8. Touch simulation: mirror mouse to virtual touch
        if self.simulate_touch {
            self.scratch.synthetic_events.clear();
            let touch_device = DeviceId(u32::MAX);
            for event in &self.scratch.events {
                match event.control_path.as_str() {
                    "Mouse/Position" => {
                        if let ActionValue::Vector2(v) = &event.value {
                            self.scratch.synthetic_events.push(RawInputEvent {
                                device_id: touch_device,
                                control_path: "TouchScreen/Finger0/Position".to_string(),
                                value: ActionValue::Vector2(*v),
                            });
                        }
                    }
                    "Mouse/Delta" => {
                        if let ActionValue::Vector2(v) = &event.value {
                            self.scratch.synthetic_events.push(RawInputEvent {
                                device_id: touch_device,
                                control_path: "TouchScreen/Finger0/Delta".to_string(),
                                value: ActionValue::Vector2(*v),
                            });
                        }
                    }
                    "Mouse/LeftButton" => match &event.value {
                        ActionValue::Bool(true) => {
                            self.scratch.synthetic_events.push(RawInputEvent {
                                device_id: touch_device,
                                control_path: "TouchScreen/Finger0/Phase".to_string(),
                                value: ActionValue::Axis(1.0), // Began
                            });
                            self.scratch.synthetic_events.push(RawInputEvent {
                                device_id: touch_device,
                                control_path: "TouchScreen/Finger0/Pressure".to_string(),
                                value: ActionValue::Axis(1.0),
                            });
                        }
                        ActionValue::Bool(false) => {
                            self.scratch.synthetic_events.push(RawInputEvent {
                                device_id: touch_device,
                                control_path: "TouchScreen/Finger0/Phase".to_string(),
                                value: ActionValue::Axis(4.0), // Ended
                            });
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }
            self.scratch
                .events
                .extend(self.scratch.synthetic_events.drain(..));
        }

        // 5. Translate raw events into raw device state
        for event in &self.scratch.events {
            process_raw_event(event, &mut self.raw_state, &mut self.interner);
        }

        // 6. Detect dominant device type and update active scheme if changed
        let detected_scheme = detect_scheme(&self.scratch.events, &self.action_maps);
        apply_detected_scheme(detected_scheme, self);

        // 7. Resolve bindings into the intent log
        self.context_stack
            .active_maps_into(&mut self.scratch.active_maps_owned);

        resolve_bindings_for_map_names(
            &self.action_maps,
            &self.scratch.active_maps_owned,
            &self.raw_state,
            &self.interner,
            &mut self.intent_log,
            &mut self.accessibility,
            self.time,
            self.frame,
            &mut self.prev_values,
            &mut self.pending_action_events,
            &mut self.interaction_states,
            self.tick_rate,
        );

        if !self.pending_action_events.is_empty() {
            tracing::debug!(
                "[input-diag] {} action event(s) resolved this frame",
                self.pending_action_events.len()
            );
        }

        // 8. Enforce consume_all contexts
        for ctx in self.context_stack.iter() {
            if ctx.descriptor.consume_all {
                self.action_maps.active_action_ids_for_map_names_into(
                    &ctx.descriptor.maps,
                    &mut self.scratch.consume_all_action_ids,
                );
                self.intent_log
                    .consume_all_for_context(&self.scratch.consume_all_action_ids, self.frame);
            }
        }
        self.scratch.consume_all_action_ids.clear();

        // 9. Capture a frame snapshot and push to rolling history
        self.action_maps.active_action_ids_for_map_names_into(
            &self.scratch.active_maps_owned,
            &mut self.scratch.active_action_ids,
        );
        let snapshot = capture(
            &self.intent_log,
            &self.scratch.active_action_ids,
            self.frame,
            self.time,
        );
        self.push_snapshot(snapshot);
    }

    /// Advance the input frame from the current raw device state without polling
    /// providers or clearing raw edges.
    ///
    /// Editor play mode uses this after it has applied a queued virtual
    /// keyboard/mouse frame. It intentionally runs the same action-map
    /// resolution and snapshot path as [`poll_tick`](Self::poll_tick), so
    /// scripts reading `InputAction` and scripts reading raw controls observe the
    /// same frame.
    pub fn resolve_current_raw_state(&mut self) {
        self.frame += 1;
        self.time += self.tick_rate;

        self.pending_scheme_changes.clear();
        self.pending_action_events.clear();

        if let Some(mut frame_input) = self.injected_frame.take() {
            filter_valid_frame_input(&self.action_maps, &mut frame_input);
            inject(&frame_input, &mut self.intent_log);
            self.push_snapshot(frame_input);
            return;
        }

        self.pending_device_connected.clear();
        self.pending_device_disconnected.clear();

        if self.rebind.is_active() {
            self.last_rebind_status = Some(self.rebind.poll(&[], self.time));
        } else {
            self.last_rebind_status = None;
        }

        self.context_stack
            .active_maps_into(&mut self.scratch.active_maps_owned);

        resolve_bindings_for_map_names(
            &self.action_maps,
            &self.scratch.active_maps_owned,
            &self.raw_state,
            &self.interner,
            &mut self.intent_log,
            &mut self.accessibility,
            self.time,
            self.frame,
            &mut self.prev_values,
            &mut self.pending_action_events,
            &mut self.interaction_states,
            self.tick_rate,
        );

        for ctx in self.context_stack.iter() {
            if ctx.descriptor.consume_all {
                self.action_maps.active_action_ids_for_map_names_into(
                    &ctx.descriptor.maps,
                    &mut self.scratch.consume_all_action_ids,
                );
                self.intent_log
                    .consume_all_for_context(&self.scratch.consume_all_action_ids, self.frame);
            }
        }
        self.scratch.consume_all_action_ids.clear();

        self.action_maps.active_action_ids_for_map_names_into(
            &self.scratch.active_maps_owned,
            &mut self.scratch.active_action_ids,
        );
        let snapshot = capture(
            &self.intent_log,
            &self.scratch.active_action_ids,
            self.frame,
            self.time,
        );
        self.push_snapshot(snapshot);
    }
}

fn validate_raw_event_value(action_maps: &ActionMapSet, event: &RawInputEvent) -> bool {
    match &event.value {
        ActionValue::Custom {
            type_id,
            schema_hash,
            actuated: _,
            actuation_amount: _,
            bytes,
        } => {
            let valid = action_maps.validate_custom_payload(*type_id, *schema_hash, bytes);
            if !valid {
                tracing::warn!(
                    "Rejected custom input payload for {}: type_id={} schema_hash={} size={} is not registered with a matching runtime schema",
                    event.control_path,
                    type_id,
                    schema_hash,
                    bytes.len()
                );
            }
            valid
        }
        _ => true,
    }
}

fn filter_valid_frame_input(action_maps: &ActionMapSet, frame_input: &mut FrameInput) {
    frame_input.actions.retain_mut(|state| {
        state.value = action_maps.normalize_action_value(std::mem::take(&mut state.value));
        let valid = if let Some(value_type) = action_maps.action_value_type(state.action_id) {
            action_maps.validate_action_value(value_type, &state.value)
        } else {
            match &state.value {
                ActionValue::Custom {
                    type_id,
                    schema_hash,
                    actuated: _,
                    actuation_amount: _,
                    bytes,
                } => {
                    action_maps.validate_custom_payload(*type_id, *schema_hash, bytes)
                }
                _ => true,
            }
        };
        if !valid {
            tracing::warn!(
                "Rejected injected input action value for action_id={}: custom payload does not match the runtime schema",
                state.action_id.0
            );
        }
        valid
    });
}

// ---------------------------------------------------------------------------
// input_poll system
// ---------------------------------------------------------------------------

pub fn input_poll(mut input: acacia_ecs::system::param::ResMut<InputResource>) {
    input.poll_tick();
}

/// Inspect the polled events to determine which device type is dominant this
/// frame. If it differs from `input.active_scheme`, update the scheme and
/// record a `SchemeChangedEvent` in `input.pending_scheme_changes`.
#[cfg(test)]
fn detect_and_update_scheme(events: &[RawInputEvent], input: &mut InputResource) {
    let detected_scheme = detect_scheme(events, &input.action_maps);
    apply_detected_scheme(detected_scheme, input);
}

fn detect_scheme(events: &[RawInputEvent], action_maps: &ActionMapSet) -> Option<String> {
    let mut has_keyboard_mouse = false;
    let mut has_gamepad = false;
    let mut has_touch = false;
    let mut event_device_types: Vec<&str> = Vec::new();

    for event in events {
        let Some((device, _control)) = event.control_path.split_once('/') else {
            continue;
        };
        if !event_device_types.contains(&device) {
            event_device_types.push(device);
        }
        match device {
            "Keyboard" | "Mouse" => has_keyboard_mouse = true,
            "Gamepad" => has_gamepad = true,
            "TouchScreen" => has_touch = true,
            _ => {}
        }
    }

    let dominant_device = if has_keyboard_mouse {
        event_device_types
            .iter()
            .copied()
            .find(|device| *device == "Keyboard" || *device == "Mouse")
    } else if has_gamepad {
        Some("Gamepad")
    } else if has_touch {
        Some("TouchScreen")
    } else {
        event_device_types.first().copied()
    };

    let configured_scheme = dominant_device.and_then(|device| {
        action_maps
            .schemes
            .iter()
            .find(|scheme| scheme.devices.iter().any(|d| d == device))
            .map(|scheme| scheme.name.as_str())
    });

    let fallback_scheme = if has_touch && !has_keyboard_mouse && !has_gamepad {
        Some("touch")
    } else if has_gamepad && !has_keyboard_mouse {
        Some("gamepad")
    } else if has_keyboard_mouse {
        Some("keyboard_mouse")
    } else {
        None
    };

    configured_scheme
        .or(fallback_scheme)
        .map(std::string::ToString::to_string)
}

fn apply_detected_scheme(new_scheme: Option<String>, input: &mut InputResource) {
    if let Some(scheme) = new_scheme {
        if input.active_scheme.as_deref() != Some(scheme.as_str()) {
            let old_scheme = input.active_scheme.take();
            input.pending_scheme_changes.push(SchemeChangedEvent {
                old_scheme,
                new_scheme: scheme.clone(),
            });
            input.action_maps.active_scheme = Some(scheme.clone());
            input.active_scheme = Some(scheme);
        }
    }
}

// ---------------------------------------------------------------------------
// process_raw_event -- public so integration tests can drive the pipeline
// ---------------------------------------------------------------------------

pub fn process_raw_event(
    event: &RawInputEvent,
    raw_state: &mut RawDeviceState,
    interner: &mut ControlPathInterner,
) {
    let parts: Vec<&str> = event.control_path.splitn(2, '/').collect();
    if parts.len() != 2 {
        return;
    }
    let (device_type, control_name) = (parts[0], parts[1]);
    if device_type == "TextInput" {
        raw_state.keyboard.push_text(control_name);
        return;
    }

    let control_id = crate::control_path::ControlId(interner.intern(&event.control_path));

    match device_type {
        "Keyboard" => match &event.value {
            ActionValue::Bool(true) => raw_state.keyboard.press(control_id),
            ActionValue::Bool(false) => raw_state.keyboard.release(control_id),
            _ => {}
        },

        "Mouse" => match control_name {
            "Delta" => {
                if let ActionValue::Vector2(v) = &event.value {
                    raw_state.mouse.delta = *v;
                }
            }
            "ScrollDelta" => {
                if let ActionValue::Vector2(v) = &event.value {
                    raw_state.mouse.scroll_delta = *v;
                }
            }
            "Position" => {
                if let ActionValue::Vector2(v) = &event.value {
                    raw_state.mouse.position = *v;
                }
            }
            _ => match &event.value {
                ActionValue::Bool(true) => raw_state.mouse.press(control_id),
                ActionValue::Bool(false) => raw_state.mouse.release(control_id),
                _ => {}
            },
        },

        "Gamepad" => {
            let gamepad = if let Some(pos) = raw_state
                .gamepads
                .iter()
                .position(|g| g.device_id == event.device_id)
            {
                &mut raw_state.gamepads[pos]
            } else {
                raw_state
                    .gamepads
                    .push(crate::raw::gamepad::GamepadState::new(
                        event.device_id,
                        "Gamepad".to_string(),
                        crate::types::GamepadModel::Generic,
                    ));
                raw_state.gamepads.last_mut().unwrap()
            };
            match &event.value {
                ActionValue::None => {}
                ActionValue::Bool(true) => gamepad.press(control_id),
                ActionValue::Bool(false) => gamepad.release(control_id),
                ActionValue::Axis(v) => gamepad.set_axis(control_id, *v),
                ActionValue::Vector2(_) => {}
                ActionValue::Vector3(_) => {}
                ActionValue::Quaternion(_) => {}
                ActionValue::Pose { .. } => {}
                ActionValue::Custom { .. } => {}
            }
        }

        "TouchScreen" => {
            let sub_parts: Vec<&str> = control_name.splitn(2, '/').collect();
            match sub_parts[0] {
                "TouchCount" => {
                    if let ActionValue::Axis(v) = &event.value {
                        raw_state.touch.touch_count = *v as u32;
                    }
                }
                finger_seg => {
                    let Some(index) = finger_seg
                        .strip_prefix("Finger")
                        .and_then(|s| s.parse::<usize>().ok())
                    else {
                        return;
                    };
                    if index >= crate::raw::touch::MAX_FINGERS {
                        return;
                    }
                    let finger = &mut raw_state.touch.fingers[index];
                    let control = sub_parts.get(1).copied().unwrap_or("");
                    match control {
                        "Position" => {
                            if let ActionValue::Vector2(v) = &event.value {
                                finger.position = *v;
                            }
                        }
                        "Delta" => {
                            if let ActionValue::Vector2(v) = &event.value {
                                finger.delta = *v;
                            }
                        }
                        "Pressure" => {
                            if let ActionValue::Axis(v) = &event.value {
                                finger.pressure = *v;
                            }
                        }
                        "Phase" => {
                            if let ActionValue::Axis(v) = &event.value {
                                let phase = match *v as i32 {
                                    1 => crate::raw::touch::TouchPhase::Began,
                                    2 => crate::raw::touch::TouchPhase::Moved,
                                    3 => crate::raw::touch::TouchPhase::Stationary,
                                    4 => crate::raw::touch::TouchPhase::Ended,
                                    5 => crate::raw::touch::TouchPhase::Canceled,
                                    _ => crate::raw::touch::TouchPhase::None,
                                };
                                finger.phase = phase;
                                update_touch_count(&mut raw_state.touch);
                            }
                        }
                        "Radius" => {
                            if let ActionValue::Axis(v) = &event.value {
                                finger.radius = *v;
                            }
                        }
                        _ => {}
                    }
                }
            }
        }

        _ => raw_state.set_generic(control_id, event.value.clone()),
    }
}

fn update_touch_count(touch: &mut crate::raw::touch::TouchState) {
    touch.touch_count = touch
        .fingers
        .iter()
        .filter(|f| {
            matches!(
                f.phase,
                crate::raw::touch::TouchPhase::Began
                    | crate::raw::touch::TouchPhase::Moved
                    | crate::raw::touch::TouchPhase::Stationary
            )
        })
        .count() as u32;
}

// ---------------------------------------------------------------------------
// InputPlugin
// ---------------------------------------------------------------------------

pub struct InputPlugin;

impl Plugin for InputPlugin {
    fn build(&self, app: &mut App) {
        app.register_settings::<crate::InputSettings>();
        if app.world.get_resource::<InputResource>().is_none() {
            #[allow(unused_mut)]
            let mut resource = InputResource::new();
            #[cfg(feature = "gilrs")]
            {
                match crate::provider_gilrs::GilrsProvider::new() {
                    Ok(provider) => resource.add_provider(Box::new(provider)),
                    Err(e) => tracing::warn!("Failed to initialize gilrs: {e}"),
                }
            }
            app.add_resource(resource);
        }
        if app
            .world
            .get_resource::<crate::cursor::CursorState>()
            .is_none()
        {
            app.add_resource(crate::cursor::CursorState::new());
        }
        app.add_event::<DeviceConnectedEvent>();
        app.add_event::<DeviceDisconnectedEvent>();
        app.add_event::<SchemeChangedEvent>();
        app.add_event::<ActionEvent>();
        app.add_system(Phase::EarlyUpdate, input_poll);
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests;
