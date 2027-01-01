# acacia-input-ffi

The C ABI that C# scripts use for input: `extern "C"` exports over
`acacia-input`.

Package: `acacia-input`. Zone: runtime.

## Responsibilities

- Exports reads and writes of `Input` (`acacia_input::engine::InputState`)
  and registers the input schedule hooks, system hooks and input asset
  loader with the scripting host. Holds no input logic of its own.

## Layout

| Module | Responsibility |
|---|---|
| `action_lookup`, `action_state`, `action_history`, `fixed` | Action ids, values, phases and history; fixed-step readers |
| `control_reads`, `device_reads`, `device_inventory`, `raw_keyboard`, `raw_mouse`, `touch`, `gestures`, `platform_users`, `system` | Raw controls, device lists, pan/pinch gesture reads, the frame number and delta, and motion sensor opt-in/permission exports |
| `users`, `schemes`, `contexts`, `names` | Users and pairing, control schemes, the context stack; interned names and layout queries |
| `bindings`, `binding_overrides`, `rebinding`, `binding_display`, `haptics` | Binding inspection, overrides and each action's processor overrides (its flags as 0 or 1 bytes), interactive rebinding, glyphs; rumble, motor curves from C# `Curve<float>` keys, trigger motors, trigger effects, the light bar and the game's rumble setting |
| `providers`, `provider_*` | Managed providers: `ManagedDevice` streams, layouts, actions and the binding panel |
| `cursor`, `text` | The cursor a script asks for, a picture (`acacia_cursor_set`, taking `FfiTextureRef`, checked and applied through `acacia_input::engine`) or a shape (`acacia_cursor_set_icon`, by its `CursorIcon` number, checked and applied through `acacia_input::engine`), and `acacia_input_test_cursor_icon_name`, which the managed tests hold the C# `CursorIcon` against; C# text input sessions on the input state, tagged with their script session, the kind of text each asks for (`FfiTextInputPurpose`, refused when it names none), the frame's submit and cancel they read, and `claim_game_text_input`, the game's window text claim, which the runtime also runs each `LateUpdate` for Rust scripts |
| `test_world`, `test_devices`, `test_haptics` | `acacia_input_test_world_*` exports for project tests; device frames carry button, axis, vector and quaternion values, and the haptics log names each output a call drove |
| `errors` | The input error a refused call keeps for C# (`acacia_input_last_error`): its type and its number, of `InputUserError`, `BindingError`, `InputContextError`, `InputRumbleError` or `TextInputError` |
| `registration`, `data_asset`, `conversions`, `common` | Hooks; `InputActionMapAsset` loading; `Ffi*` conversions |
| `ffi_types` | Includes `src/ffi_types_input.rs`, written by `acacia-bindgen` from `crates/acacia-bindgen/api/input.toml` |

## Key types

- `DOMAIN_FFI_EXPORTS`: the `input` export table.
- `ManagedDevice`: the `InputProvider` a C# provider context feeds.

## Invariants and decisions

1. Every `#[unsafe(no_mangle)]` export is in the `domain_ffi_exports!`
   table in `src/lib.rs`.
2. `script_input_providers` runs before `input_poll`, and `input_poll`
   before `script_active_transitions`, so managed providers feed the poll
   and action callbacks see its result.
3. The fixed-step hook runs only when `has_fixed_readers`, the provider
   hook only while a provider context is open.
4. Managed device ids count down below the injection queue's keyboard
   and mouse ids, skip ids a provider lists, and are never reused.
5. Asset maps are prepared without mutating the world, then swapped in
   by `apply_prepared_asset_maps`: a bad asset never half-applies.

## Dependencies

- `acacia-input` (`action-maps`), `acacia-ffi-abi`,
  `acacia-scripting-core`, `acacia-scripting-ffi`, `acacia-app`,
  `acacia-ecs`, `acacia-events`, `acacia-core`, `acacia-binary`.
  Dependent: `acacia-runtime`.

## Features

- `input-maps` enables actions, user pairing, contexts, rebinding and
  action callbacks. Disabled action exports report `input_maps` through
  the error buffer. Raw devices, controls and text stay available.
- `window`: the primary window's id for cursors and text input claims
  through `acacia-window` and `acacia-window-ffi`. `acacia-runtime`
  `acacia-window` turns it on.

## Testing

- `src/tests/`, a module per area; `every_input_export_is_registered`
  holds invariant 1 and `schedule` holds invariants 2 and 3.
- Steps: `breadth.acacia-input-ffi.full`, `breadth.acacia-input-ffi.raw`,
  `fast.bindgen-consistency`.

## Entry points

- The C exports, kept linked by `acacia-runtime` through
  `bindings/output/ffi_retain.rs`.
- `register`, called from `crates/acacia-runtime/src/package_ffi.rs`.
