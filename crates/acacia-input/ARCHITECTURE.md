# acacia-input

The engine's input pipeline: it polls providers into raw device state,
resolves each user's action maps into actions, and provides the gesture,
cursor and UI arbitration services `acacia-ui-input` reads alongside `input_poll`.

Package: `acacia-input`. Zone: runtime.

## Responsibilities

- Owns `Input` (the script-facing resource), `engine::InputState` (the
  engine-side input state) and `InputPlugin`: providers, the interner,
  device layouts, raw state, users, action maps and the events they produce.
- Resolves bindings, composites, processors, interactions, contexts and
  control schemes into per-user actions recorded in an intent log; runs
  rebinding, binding and processor overrides, pairing, haptics under the game's rumble setting, fixed-step frames and snapshots.
- Provides surface gesture recognition, UI action arbitration, prompt and
  window cursor resolution over `WindowFramesFeed` and `CursorState`; play
  input accepts unidentified key transitions the window reports.
- Ships the gilrs gamepad provider and the built-in layouts (pen and sensors too).

## Layout

| Module | Responsibility |
|---|---|
| `plugin` | `Input`, `InputState`, `InputPlugin`, `input_poll` and the events (`InputDeviceChange` for a device that came or went); `src/plugin/resource.rs` holds `poll_tick`, the other files one concern each (assets, bindings, conflicts, rebinding, users, haptics, persistence, action mode) |
| `device`, `device_control`, `keyboard`, `mouse`, `gamepad`, `touchscreen`, `pen`, `motion` | The script device API: `InputDevice`, its layout, controls, control paths and usages, `InputDeviceChange`, and the `Keyboard`, `Mouse`, `GamepadDevice`, `Touchscreen`, `PenDevice`, `GyroscopeDevice`, `AccelerometerDevice` and `AttitudeSensorDevice` views of `raw_state`, read through the `InputState` device reads the C# exports share |
| `devices`, `raw_control`, `layouts` | Per-device raw state folded into `raw_state`; reading a control path's value; `builtin_layouts` from `layouts/*.acaciadata` |
| `mapping`, `processor`, `interaction` | `ActionMapSet` of maps, actions, bindings and schemes and their resolution, with `HeldButtons`; value processors; Press, Hold, Tap, SlowTap, MultiTap, Threshold and Pulse, and Chorded and Combo, which read other actions and so resolve after every action that reads none |
| `config`, `project_input`, `settings` | `InputConfig` from input assets; the project `[input]` table; `InputSettings` |
| `context`, `accessibility`, `users`, `user_reads`, `script_session`, `intent_log`, `snapshot` | `ContextStack`; accessibility modes; per-user state, and what a script reads and pushes for a user (validity, account, scheme, devices, contexts, trace, binding names and glyphs, binding panel); `RUST_SCRIPT_SESSION` and `end_script_session`; the `IntentLog`; `FrameInput` capture and inject |
| `rebind`, `fixed`, `controls`, `action_reads` | Interactive rebinding; `InputBindingOverrides`, a user's binding paths and per-action `InputProcessorOverrides` (scale, invert, dead zone), applied to the user's effective maps and saved as one TOML document of `[overrides]` and `[processors]`; fixed-step frame history and readers, a Rust script's being an `InputFixedStepReader`; the handle types `#[controls]` emits, each naming one user (the primary one when generated) and its declared `InputValueType`, and what a script reads and sets through them: value, phase, history, bindings and processor overrides |
| `injection` | `InputQueue`, the handle to a queued provider that play sessions and tests fill from `PendingInput`; injected-control validators |
| `gesture`, `multi_tap`, `ui_bridge`, `script_cursor`, `ui_actions`, `text_edit_keys`, `text_session` | Tap, pan and pinch recognition (a cancelled contact ends without a tap) and per-window gameplay pan/pinch queues; click counts within the platform's double-click limits; UI context claims, cursor resolution, keyboard arbitration, intent polling, prompt lookup and the active device kind, which without a scheme is that of the device the user pressed last (`UserState`'s, found as scheme detection finds presses); the check and apply of the cursor shape and picture a script asks for, which stands as the script's one request among those a window's cursor resolves from, below the UI's; the default "UI" map; keys a text claim keeps; the text input sessions both script languages open, which claim text, block gameplay keys, read an Enter or Escape outside a composition as a submit or a cancel (`read_text_keys`, after each poll) unless the UI claims its on-screen keyboard open for them, which takes both keys, and give the window claim (`text_input_claim`: where the newest session composes and the kind of text it asks for) and the newest session the on-screen keyboard opens for (`newest_text_session`) |
| `provider_gilrs`, `provider_conformance` | `GilrsProvider`, and `GilrsProvider::without_haptics` for a reader that moves no motor, for which gilrs starts no force feedback thread; `haptics` keeps a pad's two motor effects and retunes them in place, `outputs` routes trigger and light bar requests, `hid_haptics` (`hid-haptics`) writes them as HID reports (`report` the bytes, `worker` the thread that owns the devices, `backend` hidapi); descriptor checks any provider can run |
| `src/engine.rs`, `src/script.rs` | Cross-crate engine plumbing (`InputState`, `input_new`, the only way to make an `Input`, `input_context_id`, context/scheme/rebind/override helpers, `check_set_cursor`, `apply_set_cursor`, `clear_cursor_request`, `check_set_cursor_icon`, `apply_set_cursor_icon`, `withdraw_cursor_picture`); explicit opt-in script API re-exports |

## Key types

- `Input` / `engine::InputState`: `Input` is the script-facing world resource with zero public fields;
  `InputState` (`of` / `of_mut`) holds the engine state (`new` / `with_config`, `add_provider`, `set_provider`,
  `add_layouts`, `poll_tick`, UI bridge, the rumble setting, and motion sensor opt-in state).
- `InputPlugin`: inserts the resources, registers `InputSettings` and the events, and schedules `input_poll`.
- `ActionMapSet`: the merged action maps and `ControlScheme`s; each `ActionMap` holds `ActionDef`s and their `Binding`s.
- `UserState`: one user's paired devices, active scheme, context stack, binding and processor overrides,
  interaction state and intent log.
- `InputQueue`, `PendingInput`: the handle to an injection provider and the held-state description play sessions apply to it each frame.
- `FixedInput`: each user's frame of one map at a fixed step; `InputPollError`: why an event or injected frame was rejected.

## Flow

`input_poll` runs in `Phase::EarlyUpdate` in `INPUT_POLL_SET`. It moves
providers out of `PendingInputProviders`, then `poll_tick`:

1. Polls every provider for raw and text events and, for devices in
   action mode, provider actions; drops malformed events into
   `rejected_events`, advances the frame and clears per-frame edges.
2. Syncs devices against the providers, sending connect and disconnect
   events, and drops events from devices no provider lists.
3. Detects each user's scheme and active maps, applies each event to its
   device, folds devices into `raw_state` and samples user bindings.
4. Completes each user's frame: interactions, phases, the intent log; then
   plays each user's motor curves into their devices' rumble.

Then it runs gameplay gestures (when UI has not claimed pointer gestures),
publishes engine events, resolves window cursors into `CursorState` when
UI is absent, and sends action, scheme, unpaired-use and rebind events.

## Invariants and decisions

1. `InputPlugin::build` is idempotent: a second call finds
   `InputPluginInstalled` and returns, keeping one poll per frame.
2. Every event is sampled as it applies, so a press and a release in one
   poll both reach the bindings.
3. An injected `FrameInput` that does not match the maps fails the tick;
   a malformed provider event is dropped and the rest of the frame runs.
4. Action maps come from input assets, never project settings
   (`InputConfigError::SettingsMaps`). Asset maps merge onto the project
   definitions in asset-id order and are validated before
   `apply_prepared_asset_maps` swaps them in, which cancels open rebinds.
5. A device a provider resolves in action mode gives its user the
   provider's actions, and that user's bindings skip it.
6. An unplugged gamepad stays in the aggregate, disconnected and with its
   buttons released, until the device returns.
7. The `action-maps` layer is off the path from a provider event to
   `raw_state`, so a build without it still polls providers and keeps
   `raw_state`, which is all a game reading raw controls needs.
8. A raw poll in steady state allocates no strings: controls travel as
   interned ids.
9. A button action starts only from a press it could read. One held while
   the action's map was inactive, a context blocked it or another scheme
   was in use reads as released until it is let go. Axes, values and
   pass-through actions read the control at once.
10. The crate forbids unsafe code, and `extern crate self as acacia_input`
   lets `#[controls]` expand inside its own tests.
11. A control a rebind captured drives no action until it is pressed again,
   and `InputState::ui_captured_controls` names it to the UI, which reads
   the window feed, until it is let go.
12. A script's contexts, text sessions and fixed-step readers carry its
   session's tag, a C# generation from 1 or `RUST_SCRIPT_SESSION`;
   `end_script_session` ends one session's and leaves the others.
13. The rumble setting covers every user's motor, motor curve, trigger motor and trigger effect calls: off, they
   check their arguments and reach no device, and turning it off stops every held device; its strength multiplies
   their intensities and effect strengths. The light bar is outside it, and play's end restores it.
15. A pad output the build or the pad lacks is no error: the request is ignored and one warning per pad and output
   says so. Trigger motors are driven on no pad. With `hid-haptics`, trigger effects reach a DualSense and the light
   bar a DualSense or DualShock 4, by USB on Linux and Windows and by Bluetooth on Linux only. Only the gamepad HID
   interface of those Sony ids is opened, shared; one that does not open is left alone. Writes run on the `acacia-hid-haptics` thread, started by the first such pad, which turns trigger effects off when the provider drops.
14. Processor overrides leave the authored maps unchanged and live in their user's effective maps. A dead zone
   replaces the inner bound of each authored `Deadzone` and `StickDeadzone` of the action's bindings in place (a
   `StickDeadzone` it reaches keeps 1 as its outer bound); invert and scale follow every authored processor as one
   `Scale` (Axis actions) or `ScaleVector2` (Vector2 actions) appended to each binding's chain.

## Dependencies

- `acacia-input-core` for the shared vocabulary; `acacia-core` for the `RingBuffer` that keeps each action's
  intents; `glam` for gesture vectors; `acacia-app`, `acacia-ecs`, `acacia-events` for plugins, resources and
  engine events; `acacia-binary` for settings values; `acacia-input-macros`, `toml` and `acacia-curve` (the `Curve`
  processor's response curve, motor curves) under `action-maps`; `gilrs` under `gilrs`; `hidapi` (its pure Rust
  `linux-native` and `windows-native` backends) under `hid-haptics`, on Linux and Windows only.
- Must not depend on `acacia-window`, `acacia-ui-api`, `acacia-ui`, `acacia-input-ffi` or `acacia-input-editor`,
  which depend on it.
- Dependents: `acacia-runtime`, `acacia`, `acacia-window` (`input-injection`), `acacia-window-script` (`input`),
  `acacia-ui`, `acacia-ui-input`, `acacia-input-ffi`, `acacia-input-editor`, `acacia-editor`, `acacia-build`.

## Features

- `action-maps` (default): the action layer and the `#[controls]` macro. Runtime edges turn it off; `acacia-runtime` `input-maps` turns it on.
- `gilrs` (default): `GilrsProvider` on Linux, macOS, Windows and wasm32, added by `InputPlugin`. `acacia-runtime` `gamepad` turns it on.
- `hid-haptics`: implies `gilrs`; the HID outputs of invariant 15. Off, or on another platform, `hidapi` is neither compiled nor linked.
- `authoring`: `InputConfig::from_toml`, `from_asset_toml` and the `InputSettings` authoring provider, for the editor and build.
- `test-support`: exposes `provider_conformance` outside the crate's unit tests; `provider_conformance_feature` uses it.

## Testing

- `src/tests/` mirrors the modules; `src/tests/plugin/` covers the poll end to end and `src/tests/raw_only/` runs
  without `action-maps`. `src/tests/provider_gilrs/` drives the pad outputs with recording motors and, under
  `hid-haptics`, a fake HID backend, and holds each report's bytes against its documented layout; no test opens a device.
- `tests/integration/`: `steady_state_poll` counts string allocations, `input_phase_gate` holds insta snapshots in
  `tests/integration/snapshots/`, `provider_conformance_feature` checks `test-support`.
- `tests/controls_diagnostics.rs` is a trybuild compile-fail test on `tests/fixtures/controls/`.
- `benches/input_frame.rs` counts frames of an app with a 100-action map and up to two users.
- Steps: `breadth.acacia-input` (`authoring`, `test-support`), `quality.input-controls-diagnostics`.

## Entry points

- `InputPlugin`, which `acacia-runtime` installs, `INPUT_POLL_SET`, and `input_poll`.
- `InputQueue::install` for injection; `INPUT_ACTION_MAP_ASSET_TYPE`, the type name of an input map asset, which the catalog lists.
- `script`: opt-in script surface re-exporting the `controls` attribute macro, `Input`, input action, map, context, rebind, binding and processor override, gesture (`GesturePhase`, `PanGesture`, `PinchGesture`), text input session, error, settings and `MotionSensorPermission` types, `ActionId`, `MapId`, `ControlId`, `InputDeviceId`, `InputUser` and `Key`.
- `engine`: cross-crate engine plumbing (`InputState`, `RUST_SCRIPT_SESSION`, context/scheme/rebind/override accessors, the script cursor shape and picture checks and applies); `__private`: every item `#[controls]` expands to, which the facade re-exports as `acacia::__private::input`.
