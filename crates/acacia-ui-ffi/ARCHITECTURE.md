# acacia-ui-ffi

The C ABI that C# scripts use for UI: `extern "C"` exports over
`acacia-ui-mount` and `acacia-ui-script`.

Package: `acacia-ui`. Zone: runtime.

## Responsibilities

- Exports `UICanvas` with its mount and clock, `TextRenderer`, element
  images, timeline writes, `UiScreenStack` and the presentation batch.
  Holds no UI logic: each export checks its arguments and calls in.

## Layout

| Module | Responsibility |
|---|---|
| `canvas`, `mount`, `text_renderer`, `render_texture`, `timeline`, `screen_flow` | The component, element-image, timeline and screen-stack exports |
| `direct`, `presentation` | `acacia_ui_presentation_execute` and its release; `acacia_ui_presentation_canvas_alive` |
| `helpers`, `ffi_types` | `FfiUiCanvas`, `FfiUiCanvasMount`, enum codes, validation; `src/ffi_types_ui.rs`, written by `acacia-bindgen` from `crates/acacia-bindgen/api/ui.toml` |
| `tween_test_fixtures` | `acacia_test_tween_ui_*` exports (`test-fixtures`) |

## Key types

- `DOMAIN_FFI_EXPORTS`: the `acacia-ui-ffi` export table.

## Invariants and decisions

1. Every `#[unsafe(no_mangle)]` export is in the `domain_ffi_exports!`
   table in `src/lib.rs`; the fixture exports only with `test-fixtures`.
2. A presentation batch runs on the world entered on this thread, else
   through the bound `UiPresentationProxy`, which refuses a batch that
   needs the live world with `Unsupported`. The caller hands the result
   back once to `acacia_ui_presentation_result_release`.
3. Only `TextRenderer` writes defer during script dispatch
   (`push_world_command`); its getters read the pending overlay first.

## Dependencies

- `acacia-ui-mount`, `acacia-ui-script`, `acacia-ui-api`,
  `acacia-ui-core`, `acacia-scripting-core`, `acacia-scripting-ffi`;
  `acacia-ffi-abi` on Windows MSVC. Dependent: `acacia-script-cs`.

## Testing

- Unit tests in `src/tests/ui/`; `acacia-ui` integration tests call the
  exports; `acacia-tween` tests include `src/tween_test_fixtures/` files.
- Steps: `breadth.acacia-ui-ffi`, `fast.bindgen-consistency`,
  `gpu.ui-scripting-ffi-images`, `tween.native-ui`,
  `breadth.acacia-script-cs.ui-presentation`.

## Entry points

- The C exports, kept linked by `acacia-runtime` through
  `bindings/output/ffi_retain.rs` under its `acacia-ui` feature.
- `register` installs the `UICanvas` and `TextRenderer` component probes;
  `acacia-script-cs` calls it from
  `crates/acacia-script-cs/src/package_ffi.rs`, and turns on
  `test-fixtures` and `test-support` in its test builds.
