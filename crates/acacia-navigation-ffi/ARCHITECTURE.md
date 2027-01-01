# acacia-navigation-ffi

The C ABI that C# scripts use for the navigation settings both dimensions
share, and the helpers the 2D and 3D navigation C ABI crates build on.

Package: `acacia-navigation`. Zone: runtime.

## Responsibilities

- Exports the per-agent-type area costs over `NavAreaCosts` and the
  debug overlay controls over `NavDebugConfig`.
- Holds the path and agent plumbing the dimension `-ffi` crates share;
  path queries stay with the world they read, in those crates.

## Layout

| Module | Responsibility |
|---|---|
| `area_costs`, `navigation_debug` | The seven exports, each reading or writing one resource on the script's world |
| `component` | `FfiNavMeshAgent` and `FfiNavMeshSurface`, one layout for both dimensions, `nav_agent_settings!`, and reading and writing a component's settings and lists |
| `query` | `write_path_into_buffer`, `AsyncPathTable` and `AsyncPathState`, `query_world_resource`, and the agent helpers (`agent_set_destination`, `agent_move`, `read_agent_out`, ...) |
| `status` | The shared status codes (`TRUNCATED`, `ERROR_NO_WORLD`, `ERROR_PENDING`, ...) and the `u8` booleans `FFI_TRUE`, `FFI_FALSE`, `FFI_ERROR` |

## Key types

- `DOMAIN_FFI_EXPORTS`: the `acacia-navigation-ffi` export table.
- `AsyncPathTable<V, H>`: an `acacia_ffi_abi::SyncHandleTable` of path
  requests, so a destroyed handle never names a later path; the first
  successful take promotes the entry to `Ready`, so a retry with a
  larger buffer reads the same path.

## Invariants and decisions

1. Every `#[unsafe(no_mangle)]` export is in the `domain_ffi_exports!`
   table in `src/lib.rs`.
2. An area cost is kept whether or not a navmesh is loaded; an
   out-of-range area or invalid cost is an `InvalidArgument` with the
   reason in the error buffer. The C ABI carries agent type and area ids
   as bare integers and wraps them in `NavAgentTypeId` and `NavAreaId`
   at the export.
3. Resource writes route through `acacia_navigation::engine` check/apply
   helpers and `acacia_scripting_core::checked_write::write_resource`.
4. A component's settings cross as one struct. A write sets what differs
   from the component, so a value a file brought in out of range refuses
   only a write of that value, and a refused write changes nothing.
5. The `u8` helpers here (`ffi_bool`, `read_agent_bool`,
   `sample_world_resource`) answer `FFI_TRUE` or `FFI_FALSE`, and
   `FFI_ERROR` when they cannot answer, so a failure is never read as a
   valid boolean.

## Dependencies

- `acacia-navigation`, `acacia-ffi-abi`, `acacia-scripting-core`,
  `acacia-ecs`, `acacia-core`.
- Dependents: `acacia-navigation2d-ffi`, `acacia-navigation3d-ffi`,
  `acacia-runtime`.

## Testing

- `src/tests/`: `every_navigation_export_is_registered` holds invariant
  1; the rest drive the exports against a `World` with the resources.
- Steps: `breadth.acacia-navigation-ffi`.

## Entry points

- The C exports, described in `crates/acacia-bindgen/api/navigation.toml`
  and `crates/acacia-bindgen/api/navigation_debug.toml`, and kept linked
  by `bindings/output/ffi_retain.rs`.
- `register`, called from `crates/acacia-runtime/src/package_ffi.rs`.
