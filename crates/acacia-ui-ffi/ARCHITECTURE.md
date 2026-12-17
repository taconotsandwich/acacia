# acacia-ui-ffi

The C ABI that C# scripts use for UI: `extern "C"` exports over
`acacia-ui-mount` and `acacia-ui-script`.

Package: `acacia-ui`. Zone: runtime.

## Responsibilities

- Exports `UICanvas` with its mount and clock, `TextRenderer`, element
  images, `UIScreenStack` and the presentation batch. Holds no UI logic:
  each export checks its arguments and calls in.

## Layout

| Module | Responsibility |
|---|---|
| `canvas`, `mount`, `text_renderer`, `render_texture`, `screen_flow` | The component, element-image and screen-stack exports |
| `direct`, `presentation` | `acacia_ui_presentation_execute` and its release; `acacia_ui_presentation_canvas_alive` |
| `managed_listener` | `ManagedListener`: the GC handle of a C# `UIListener`, owned by its listener slot; the release list and the frame system that sends it as `ReleaseGCHandles` |
| `helpers`, `ffi_types` | `FfiUICanvas`, `FfiUICanvasMount`, enum codes, validation; `src/ffi_types_ui.rs`, written by `acacia-bindgen` from `crates/acacia-bindgen/api/ui.toml` |

## Key types

- `DOMAIN_FFI_EXPORTS`: the `acacia-ui-ffi` export table.

## Invariants and decisions

1. Every `#[unsafe(no_mangle)]` export is in the `domain_ffi_exports!`
   table in `src/lib.rs`.
2. A presentation batch runs on the world entered on this thread, else
   through the bound `UIPresentationProxy`, which refuses a batch that
   needs the live world with `Unsupported`. Live result buffers stay owned
   by a `HandleTable` until `acacia_ui_presentation_result_release`
   reclaims them; releasing a stale or already-freed buffer returns
   `StatusCode::InvalidHandle`.
3. Only `TextRenderer` writes defer during script dispatch
   (`push_world_command`); its getters read the pending overlay first.
4. A managed listener's slot owns the GC handle C# allocated for its
   delegate. `acacia_ui_presentation_execute` turns the handle an
   `AddEventListener` names into a `ManagedListener` only when the
   listener is installed; C# frees a handle the batch refused. A call
   crosses as one `DispatchUIEvent` carrying the handle, through the
   scripting command window. A dropped slot queues its handle on a
   process-wide release list, which `ui_managed_listener_release` sends
   in `EarlyUpdate` as `ReleaseGCHandles` and keeps while no managed
   dispatch can take it. The administrative reset of play exit clears the
   list: the runtime has removed every managed slot by then, and C#'s
   play exit frees every handle it still holds.

## Dependencies

- `acacia-ui-mount`, `acacia-ui-script`, `acacia-ui-api`,
  `acacia-ui-core`, `acacia-ffi-abi`, `acacia-scripting-core`,
  `acacia-scripting-ffi`. `test-fixtures` adds `acacia-ui-compiler`.
  Dependent: `acacia-runtime`.

## Testing

- Unit tests in `src/tests/ui/`; `tests/ui_presentation.rs` drives
  CoreCLR presentation and proxy probes via `acacia-script-cs::test_harness`;
  `acacia-ui` integration tests call the exports.
- Steps: `breadth.acacia-ui-ffi`,
  `fast.bindgen-consistency`, `gpu.ui-scripting-ffi-images`.

## Entry points

- The C exports, kept linked by `acacia-runtime` through
  `bindings/output/ffi_retain.rs` under its `acacia-ui` feature.
- `register` installs the `UICanvas` and `TextRenderer` component probes,
  the managed listener release system and its administrative reset;
  `acacia-runtime` calls it from
  `crates/acacia-runtime/src/package_ffi.rs`, and turns on
  `test-fixtures` in its test builds.
