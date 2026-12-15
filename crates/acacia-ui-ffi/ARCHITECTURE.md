# acacia-ui-ffi

The C ABI that C# scripts use for UI: `extern "C"` exports over
`acacia-ui-mount` and `acacia-ui-script`.

Package: `acacia-ui`. Zone: runtime.

## Responsibilities

- Exports `UiCanvas` with its mount and clock, `TextRenderer`, element
  images, `UiScreenStack` and the presentation batch. Holds no UI logic:
  each export checks its arguments and calls in.

## Layout

| Module | Responsibility |
|---|---|
| `canvas`, `mount`, `text_renderer`, `render_texture`, `screen_flow` | The component, element-image and screen-stack exports |
| `direct`, `presentation` | `acacia_ui_presentation_execute` and its release; `acacia_ui_presentation_canvas_alive` |
| `helpers`, `ffi_types` | `FfiUiCanvas`, `FfiUiCanvasMount`, enum codes, validation; `src/ffi_types_ui.rs`, written by `acacia-bindgen` from `crates/acacia-bindgen/api/ui.toml` |

## Key types

- `DOMAIN_FFI_EXPORTS`: the `acacia-ui-ffi` export table.

## Invariants and decisions

1. Every `#[unsafe(no_mangle)]` export is in the `domain_ffi_exports!`
   table in `src/lib.rs`.
2. A presentation batch runs on the world entered on this thread, else
   through the bound `UiPresentationProxy`, which refuses a batch that
   needs the live world with `Unsupported`. Live result buffers stay owned
   by a `HandleTable` until `acacia_ui_presentation_result_release`
   reclaims them; releasing a stale or already-freed buffer returns
   `StatusCode::InvalidHandle`.
3. Only `TextRenderer` writes defer during script dispatch
   (`push_world_command`); its getters read the pending overlay first.
The managed listener host dispatches through the scripting command window.

## Dependencies

- `acacia-ui-mount`, `acacia-ui-script`, `acacia-ui-api`,
  `acacia-ui-core`, `acacia-ffi-abi`, `acacia-scripting-core`,
  `acacia-scripting-ffi`. `test-fixtures` adds `acacia-ui-compiler`.
  Dependent: `acacia-runtime`.

## Testing

- Unit tests in `src/tests/ui/`; `tests/ui_presentation.rs` drives
  CoreCLR presentation and proxy probes via `acacia-script-cs::test_harness`;
  `acacia-ui` integration tests call the exports.
- Steps: `breadth.acacia-ui-ffi`, `breadth.acacia-ui-ffi.ui-presentation`,
  `fast.bindgen-consistency`, `gpu.ui-scripting-ffi-images`.

## Entry points

- The C exports, kept linked by `acacia-runtime` through
  `bindings/output/ffi_retain.rs` under its `acacia-ui` feature.
- `register` installs the `UiCanvas` and `TextRenderer` component probes;
  `acacia-runtime` calls it from
  `crates/acacia-runtime/src/package_ffi.rs`, and turns on
  `test-fixtures` in its test builds.
