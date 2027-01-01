# acacia-input-core

The input vocabulary that providers, windows and the input pipeline share:
control paths and ids, raw device state, the provider trait, device
layouts, cursor and pointer requests, and the per-window input feed.

Package: `acacia-core`. Zone: runtime.

## Responsibilities

- Defines what a provider reports (`InputProvider`, `RawInputEvent`,
  `InputDeviceDescription`) and the raw per-device state those events fill.
- Resolves device layouts and their `extends` chains, and checks that a
  device lists the controls its layout declares.
- Carries the cursor, pointer and window-feed types that `acacia-window`
  and `acacia-winit` exchange with `acacia-input` without depending on it.
- Holds no systems, plugins or action logic; those live in `acacia-input`.

## Layout

| Module | Responsibility |
|---|---|
| `control_path` | `ControlId`, `ActionId`, `MapId`, `InputDeviceId`, `InputUser` and the `ControlPathInterner` |
| `provider` | The `InputProvider` trait, `InputProviderRegistry`, `PendingInputProviders`, reserved built-in device id constants (`KEYBOARD_DEVICE_ID`..`ATTITUDE_SENSOR_DEVICE_ID`, `FIRST_DYNAMIC_DEVICE_ID`), device and event types, `NullProvider` and `MockProvider` |
| `raw` | `RawDeviceState` over `keyboard`, `mouse`, `gamepad` and `touch` state (a contact slot's phase is `None` while it holds no contact, `0` in its `Finger<n>/Phase` control); the `Key` enum, `KEY_NAMES` and `KEY_PATHS` in `src/raw/keys.rs`; `TextInputPurpose`, the kind of text a field or session asks for |
| `layout` | `LayoutFile`, `LayoutTable`, `Layout`, `ResolvedControl`, `LayoutError` |
| `types` | `InputValue`, `InputValueKind`, `ActionPhase`, `ActionType`, custom value schemas, `GamepadModel`, `GamepadStick`, `GamepadTrigger`, `InputTriggerEffect`, `InputControlBindingKind`, `MotionSensorPermission` |
| `cursor`, `pointer` | `CursorState` (with `TextureRef` picture slot and pending-resolution state), `CursorMode`, `CursorIcon`, `CursorError` (why a picture was refused), `PendingCursorPicture`, `WindowCursorImage`; `PointerId`, the one id of a mouse, finger or pen in every event, touch and gesture (0 is the mouse), `PointerCapabilities` and `PointerOperation` |
| `engine` | What the pipeline and the C ABI need of the types scripts only see whole: an action value taken apart (`ActionValueParts`), and the numbers of `InputValueKind` and `InputControlBindingKind` |
| `window_feed` | `WindowFramesFeed`, its per-window `WindowFeedFrame` records, and `WINDOW_INPUT_FEED_SET` |
| `key_labels`, `hash`, `script` | `KeyLabels` over a US fallback; the fixed-seed `HashMap` and `HashSet`; opt-in script vocabulary re-exports (`ActionId`, `ControlId`, `CursorIcon`, `CursorMode`, `InputDeviceId`, `InputUser`, `Key`, `TextInputPurpose`, `MapId`, `PlatformUserId`, `TouchPhase`, `ActionPhase`, `GamepadStick`, `GamepadTrigger`, `InputControlBindingKind`, `InputTriggerEffect`, `InputValue`, `InputValueKind`, `MotionSensorPermission`) |

## Key types

- `InputProvider`: a `Send + Sync` source of devices. `poll` appends
  `RawInputEvent`s with interned `ControlId`s; `resolution` says whether a
  device's controls go through the user's bindings
  (`InputResolution::Bindings`) or arrive as `ProviderActionEvent`s from
  `poll_actions` (`InputResolution::Actions`).
- `InputProviderRegistry`: an `InputProvider` over many providers; every
  per-device call (haptics, display names, glyphs) reaches only the
  provider that owns the device. Motors are the one required haptic
  output; trigger motors, trigger effects and the light bar default to
  nothing, for a provider whose devices lack them, and `stop_haptics`
  ends all of them. `set_motion_sensors_enabled` and
  `motion_sensor_permission` forward motion sensor opt-in and permission
  queries across providers.
- `PendingInputProviders`: the resource a platform backend such as
  `acacia-winit` hands its provider through before the input pipeline
  takes it.
- `ControlPathInterner`: maps "Layout/control" paths to `ControlId`s.
- `ActionId`, `MapId`: 64-bit ids from `from_key`, an xxh64 hash with
  seed 0 of the action or map key.
- `LayoutTable`: every known layout with inheritance resolved. A layout
  that extends another has all of its base's controls and usages, and a
  control keeps the name of the layout that declares it ("Gamepad/South").
- `RawDeviceState`: keyboard, mouse, gamepad, touch and generic control
  state for the current frame; `begin_frame` clears the per-frame edges.
  The keyboard also holds the frame's text: what was committed, the
  composition, whether the input method composed this frame, and whether
  the player submitted or cancelled the text (`acacia-input` and the engine
  UI's on-screen keyboard record those two; text sessions read them).
- `WindowFramesFeed`: a window-neutral snapshot of each window's pointer,
  wheel, key and text events (a pointer edge says whether the platform
  cancelled the press), with the platform's double-click limits
  (`FeedDoubleClick`). `acacia-window` writes it in `WINDOW_INPUT_FEED_SET`
  and `acacia-input` and `acacia-ui-input` read it. The key records share
  one sequence and text preserves key origin.
- `CursorState`: the cursor each window should show. `acacia-input`
  writes the requests and the window backend drains and applies them.

## Invariants and decisions

1. Input maps use `foldhash::fast::FixedState` through the `hash` module.
   `Input` is handed to native plugin scripts as host memory, and
   a plugin dylib links its own `hashbrown`; a per-process seed would
   make lookups silently miss across that boundary. The keys are paths
   and ids the engine mints, so collision flooding is not a concern.
2. `ActionId::from_key` and `MapId::from_key` match the ids
   `acacia-input-macros` and the C# `InputActionsGenerator` compute; all
   three use xxh64 with seed 0.
3. `Key` is named by the W3C `KeyboardEvent.code` and keeps the order of
   winit's `KeyCode` and the C# `Key` enum. "Keyboard/KeyW" is the key a
   US layout prints W on, wherever the active layout puts W; `KeyLabels`
   gives the label the installed layout prints.
4. A layout set fails to load on a duplicate layout, an unknown base, an
   `extends` cycle, or a duplicate control or usage (`LayoutError`).
   `Layout::declaration_errors` reports a device whose controls differ
   from its layout's.
5. `CursorIcon` is an engine-owned set that is `#[non_exhaustive]`: a
   backend shows the default shape for one it has not mapped. One list
   defines the shapes, their numbers and `CursorIcon::ALL`; a shape's
   number is its place in `ALL` and the byte the C ABI and the C# enum
   carry it as. `CursorIcon::Hidden` is a shape rather than the absence of
   a request, and `PointerOperation::for_icon` is the one place that says
   hiding is a visibility call.
6. The crate forbids unsafe code.

## Dependencies

- `acacia-core` (without default features) and `acacia-ecs` for
  resources; `hashbrown`, `foldhash`, `xxhash-rust`, `serde`,
  `thiserror`; `toml` under `layout-files`.
- Must not depend on `acacia-input`, `acacia-window` or `acacia-winit`,
  which depend on it.
- Dependents: `acacia-input`, `acacia-window`, `acacia-winit`,
  `acacia-ui-input`, `acacia-ui`; `acacia-script-host` and
  `acacia-editor-rs` for `Key`.

## Features

- `layout-files`: `LayoutFile::parse` reads a typed `.acaciadata` source
  with `type = "acacia.input.inputdevicelayout"`. `acacia-input` turns it on
  under `action-maps`; `acacia-winit` turns it on in its tests.

## Testing

- `src/tests/`, a module per source module, with `src/tests/raw/` split
  by device and `src/tests/provider/platform_users.rs` for platform user
  ids.
- Step: `breadth.acacia-input-core`.

## Entry points

- None; the crate is a library of types. `acacia-input` re-exports its
  `control_path`, `cursor`, `hash`, `layout`, `pointer`, `provider`, `raw`,
  `types` and `window_feed` modules and `Key`.
