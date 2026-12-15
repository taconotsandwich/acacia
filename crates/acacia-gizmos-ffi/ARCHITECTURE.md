# acacia-gizmos-ffi

The C ABI that C# scripts use for gizmos: `extern "C"` exports that
submit encoded 2D and 3D command streams to `acacia-gizmos` and edit its
group configuration.

Package: `acacia-rendering`. Zone: runtime.

## Responsibilities

- Exports batch submission (`acacia_gizmos2d_submit_batch`,
  `acacia_gizmos3d_submit_batch`), global and per-group switches and
  styles, and clearing (`acacia_gizmos2d_clear`, `acacia_gizmos3d_clear`,
  `acacia_gizmos_clear`). Holds no drawing or decoding of its
  own: `GizmoCommandDecoder` in `acacia-gizmos` reads every stream.
- Owns the descriptor `api/gizmos.toml`, from which `acacia-bindgen`
  writes the C header, the managed P/Invokes and the retention table.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | Every export, the `domain_ffi_exports!` table and `register` |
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
2. Every export inserts `GizmoConfigStore`, `Gizmos2D` and `Gizmos3D`
   when the world lacks them, so scripts work before `GizmosPlugin`
   runs. A malformed stream returns `InvalidArgument` with the decoder's
   message as the last error; no world returns `InternalError`.
3. `acacia_gizmos_set_group_style` validates before writing: the width
   scale must be finite and positive, opacity in `0..=1`, and the depth
   override `-1` (none) or a tag `GizmoDepthMode::from_raw` accepts.

## Dependencies

- `acacia-gizmos`, `acacia-scripting-core`, `acacia-ecs`;
  `acacia-ffi-abi` on Windows MSVC. Dependent: `acacia-script-cs`.

## Testing

- `src/tests/mod.rs` drives the exports inside `enter_world`: stream
  round trips through `GizmoCommandEncoder`, config round trips,
  rejection of bad bytes and of calls without a world.
- Steps: `breadth.acacia-gizmos-ffi`; `fast.bindgen-consistency` checks
  the bindings generated from `api/gizmos.toml`.

## Entry points

- The C exports, kept linked by `acacia-runtime` through
  `bindings/output/ffi_retain.rs`.
- `register`, a no-op that `crates/acacia-script-cs/src/package_ffi.rs`
  calls under the `acacia-rendering` feature.
