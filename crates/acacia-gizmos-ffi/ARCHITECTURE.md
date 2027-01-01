# acacia-gizmos-ffi

The C ABI that C# scripts use for gizmos: `extern "C"` exports that
submit encoded 2D and 3D command streams to `acacia-gizmos`, edit its
group configuration and read and write its renderer components.

Package: `acacia-rendering`. Zone: runtime.

## Responsibilities

- Exports batch submission (`acacia_gizmos2d_submit_batch`,
  `acacia_gizmos3d_submit_batch`), global and per-group switches and
  styles, and clearing (`acacia_gizmos2d_clear`, `acacia_gizmos3d_clear`,
  `acacia_gizmos_clear`), and the tint, group, layers and gizmo of a
  `GizmoRenderer2D` or `GizmoRenderer3D` (`acacia_gizmos_renderer*`). Holds no drawing or decoding of its
  own: `GizmoCommandDecoder` in `acacia-gizmos` reads every stream.
- Owns the descriptor `api/gizmos.toml`, from which `acacia-bindgen`
  writes the C header, the managed P/Invokes and the retention table.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | The stream, configuration and clear exports, the `domain_ffi_exports!` table and `register` |
| `src/renderer.rs`, `src/component_probe.rs` | `FfiGizmoRenderer`, the renderer exports and the probe that tells C# which entity has one |
| `api/gizmos.toml` | The `gizmos` descriptor domain that `acacia-bindgen` reads (`API_SOURCE_DIRS`) |

## Key types

- `DOMAIN_FFI_EXPORTS`: the `gizmos` export table.

## Invariants and decisions

1. Managed code batches calls: `GizmoCommandWriter` in
   `dotnet/Acacia/Engine/Gizmos/GizmoCommandWriter.cs` encodes, per
   thread, the little-endian `AGZM` stream that `GizmoCommandDecoder`
   reads, and submits it at the script frame flush
   (`ScriptBridge.RegisterFrameFlush`). A format change is made on both
   sides.
2. Every stream and configuration export inserts `GizmoConfig`, `Gizmos2D` and `Gizmos3D`
   when the world lacks them, so scripts work before `GizmosPlugin`
   runs. A malformed stream returns `InvalidArgument` with the decoder's
   message as the last error; no world returns `InternalError`.
3. `acacia_gizmos_set_group_style` routes through `checked_write`,
   decodes the depth override (`-1` or a depth mode tag, whose occluded
   alpha lies in `0..=1`) and then runs the same
   `engine::check_set_group_style` as `GizmoConfig::set_group_style`:
   finite positive width scale, opacity in `0..=1`.
4. A release player draws nothing: a submitted stream is still decoded
   and validated, and the recorder it replays onto drops every call.

## Dependencies

- `acacia-gizmos`, `acacia-ffi-abi`, `acacia-scripting-core`,
  `acacia-scripting-ffi` (the component probe), `acacia-app`,
  `acacia-core`, `acacia-ecs`. Dependent: `acacia-runtime`.

## Testing

- `src/tests/mod.rs` drives the exports inside `enter_world`: stream
  round trips through `GizmoCommandEncoder`, config round trips,
  rejection of bad bytes and of calls without a world;
  `src/tests/renderer.rs` the component exports and the probe.
- Steps: `breadth.acacia-gizmos-ffi`; `fast.bindgen-consistency` checks
  the bindings generated from `api/gizmos.toml`.

## Entry points

- The C exports, kept linked by `acacia-runtime` through
  `bindings/output/ffi_retain.rs`.
- `register` retains the export table;
  `crates/acacia-runtime/src/package_ffi.rs` calls it under the
  `acacia-rendering` feature.
