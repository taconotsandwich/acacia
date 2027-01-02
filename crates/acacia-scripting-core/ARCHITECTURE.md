# acacia-scripting-core

The language-neutral core of scripting: script identity, the deferred
command queue, the world borrow scopes, the managed dispatch packets and
the core C exports that every script host and domain `-ffi` crate builds on.

Package: `acacia-core`. Zone: runtime.

## Responsibilities

- Owns `ScriptTypeId`, the status and last-error ABI, handle ids, the
  deferred `CoreCommand` queue, the thread-local world frames behind every
  export, the packet wire to the C# host, and managed script storage.
- Is the meeting point of the languages: Rust script claims and methods
  are published here so the managed side never depends on
  `acacia-script-host`.
- Defines no domain behavior; domain crates use `push_world_command` and
  `domain_ffi_exports!`.

## Layout

| Module | Responsibility |
|---|---|
| `script_host`, `script_reload`, `status`, `error_buffer` | `ScriptTypeId`, `CallbackMask`, `ScriptReloadMode`; `StatusCode`, the last-error buffer behind `acacia_error_get_last` and the typed refusal behind `acacia_error_take_refusal` |
| `handle_ids`, `hook_registry` | One id space for asset, asset group, zone and MIDI device handles; `Registry`, the owner-keyed callbacks packages register |
| `script_commands` | `CoreCommand` (with the hierarchy verbs `SetParent`, `RemoveParent` and `ReparentKeepingWorldPose`, `TeleportTransform` and `TeleportTransform2D`), `WorldCommand`, `DeferredCommandScope`, `DeferredWorldScope`, the flush, the overlays of what a dispatch wrote (`acacia_ecs::id_map` maps that keep the room of the largest dispatch) and activity observers |
| `ffi`, `types`, `conversions` | Core C exports (entity, component, hierarchy, name, time (in a managed phase the scale and pause sets change the phase's `TimeSnapshot` and read back at once; the phase applies them to `Time`), events, `transform3d::{local, world}`, `transform2d::{local, world}`); `world_transform_{2d,3d}`, the one world pose read of scripts and domain exports, which shows applied and pending moves before propagation stores them; `world_ptr` frames; `Ffi*` types and inline layout assertions; `conversions::texture_ref`, the checked decoder of a script's `FfiTextureRef` |
| `domain_ffi`, `scripted_component`, `checked_write`, `host_marker` | `domain_ffi_exports!` and export retention; whole-component and `check`/`apply` deferred reads and writes for domain exports, where reads and checks borrow and a dispatch clones a component or resource for its first accepted write only; `acacia_ffi_main_program_marker` |
| `dispatch`, `managed_dispatch`, `managed_phase_dispatch`, `managed_control_dispatch` | `ScriptDispatcher`, the managed play gate (`ManagedPlayError`), phase and control packets, poisoning |
| `script_packet` | The packet wire (`wire`, `Opcode`), `limits`, `revision`, prepared reference transactions (`transaction::{digests, error}`) |
| `script_type_map`, `script_quarantine`, `script_rpc`, `managed_lifecycle` | Registration sets of script types (`NetworkContractError`, `ScriptRpcRegistrationError`; staged sets inherit active fixed-blob metadata only when the layout fingerprint matches), refused types, RPC methods, lifecycle descriptors |
| `native_script_claims`, `native_script_methods` | Rust script ids and methods published for the managed side |
| `managed_script_store`, `script_slot`, `managed_component`, `script_mutation` | Managed script instances per entity, their GC handles and fixed blobs, the mutation journal |
| `script_teardown`, `script_fatal`, `bootstrap_error`, `play_load_error`, `report_slot` | Despawn teardown and the detach hooks (`register_detach_hook`), run for one attachment of a script of either language by `run_attachment_detach_hooks` and for managed ones by `run_detach_hooks` and `run_entity_detach_hooks`, engine-access fatals, process-wide failure messages |
| `assets`, `requested_assets`, `data_store`, `data_dispatch`, `spawn`, `zone_schema_records` | Asset operations over an explicit world (`store_loader_handle` writes a table handle's loader handle into a caller's typed slot), package-registered asset request ids, data assets and managed `[ProjectSettings]` claims, deferred node spawns, `NATIVE_ZONE_SCHEMAS` (`ZoneSchemaError`) |

## Key types

- `ScriptTypeId`: the xxh64 of a script's fully-qualified name, one id
  space for every language (`from_name`, `from_raw_unchecked` for wire or
  FFI ids, `value` for the raw hash).
- `CoreCommand`: a structural world change (despawn, parent, component
  insert or remove, active, recursive clone) queued during dispatch.
  `WorldCommand` carries a domain closure.
- `DeferredCommandScope`: a nested queue slice kept only after `commit`.
- `ScriptDispatcher`: holds the one reverse packet crossing,
  `ManagedScriptDispatchPacketFn`, for every phase and control event.
- `ManagedScriptStore`: managed instances keyed by entity and
  `ScriptTypeId`; each `ManagedScriptEntry` holds a `ScriptSlot` and a
  `FixedFieldAllocation`. `ScriptMutationJournal` records their changes
  for replication in `acacia-net`.

## Flow

1. The host registers types in a set (`begin_registration_set`,
   `commit_registration_set`); a refused type goes to `ScriptQuarantine`.
2. The driver in `acacia-scripting-ffi` opens a deferred window and calls
   `dispatch_phase`, which encodes one `Opcode::DispatchPhase` packet and
   crosses once through `ScriptDispatcher`. While `is_deferred` holds,
   exports queue structural changes as `CoreCommand` values; the
   `PendingTransform3D` and `PendingTransform2D` overlays give scripts
   read-your-writes on transforms.
3. The driver calls `flush_core_commands`; any `SetActive` fires
   `register_activity_observer` observers in the same drain. A command that
   fails as it applies goes to the enclosing `CommandStatusScope`, or to the
   log when there is none. `bail_if_managed_dispatch_failed` turns
   engine-access fatals into poison and a native panic.
4. Control events go through `dispatch_controls`, or
   `dispatch_or_defer_controls` while a dispatch is running. Despawns run
   `fire_entity_script_teardown` via `install_script_teardown_observer` in
   `acacia-scripting-ffi`.

## Invariants and decisions

1. C# names use `.` and Rust names use `::`, so `ScriptTypeId` values of
   the two languages never collide; `NativeScriptClaims` makes a collision
   that does occur a boot error.
2. Every export runs inside a frame of `world_ptr`. A frame derives from a
   live exclusive borrow and lends it to one party at a time
   (`with_world`, `with_world_mut`, `cross_world`).
3. A dropped uncommitted `DeferredCommandScope` truncates its own suffix
   and keeps the outer prefix. Drop never panics; it leaks reserved clone
   roots to `take_leaked_reserved_roots` instead.
4. Queued commands apply in order and skip dead targets. A parent change
   checks `edge_allowed` from `acacia-script-fields` first.
5. A managed exception never unwinds across the boundary. The host
   reports engine-access fatals to the native side, where `bail_if_fatal`
   panics. A UI control carries a listener batch and returns its outcome
   word; `ReleaseGCHandles` carries GC handles the native side dropped,
   which C# frees.
6. A failed dispatch poisons the world (`is_managed_dispatch_poisoned`)
   until `reset_managed_dispatch_after_play_exit`. `ReverseDispatchGate`
   asserts that reverse dispatch cannot re-enter.
7. `PACKET_MAGIC` mirrors `Magic` in
   `dotnet/Acacia/Engine/ScriptPacketWire.Core.cs`; the fixed-arena limits
   in `limits` are const-asserted equal to `fixed_field_arena`.
8. The generated `Ffi*` types and their inline layout assertions come from
   `bindings/output/ffi_types.rs`, written by `acacia-bindgen` and never
   edited by hand; core `Ffi*` types in `types` assert their own layouts.
9. A domain crate's `DOMAIN_FFI_EXPORTS` must list every `no_mangle`
   export in its sources; `unregistered_domain_ffi_exports` scans them,
   and `acacia-runtime` retains the tables so the linker keeps them.
10. Without `std` the crate is `no_std` with `alloc`, and the error
    buffer is process-global.

## Dependencies

- `acacia-script-fields` (field storage, `node_guard`), `acacia-core`,
  `acacia-ecs`, `acacia-events`, `acacia-binary`, `acacia-ffi-abi`, `glam`.
  `linkme` collects `NATIVE_ZONE_SCHEMAS`. `managed` adds `acacia-app` and
  `acacia-script-time`; `assets` adds `acacia-loader`.
- Must not depend on `acacia-scripting-ffi`, `acacia-script-host`,
  `acacia-script-cs`, `acacia-node` or a domain `-ffi` crate (cycles).
- Dependents: `acacia-scripting-ffi`, every domain `-ffi` crate,
  `acacia-script-host`, `acacia-script-cs`, `acacia-net`, `acacia-runtime`,
  `acacia-boot`, `acacia-build`, the editor crates, `acacia-zone` and
  `acacia-test-host`.

## Features

- `std` (default): delegates the last-error buffer to `acacia-ffi-abi`.
- `managed-data`: `script_packet` and `script_type_map`, without a host;
  the `replication` feature of `acacia-script-host` turns it on.
- `assets`: the `assets` module without `managed`, for games that script
  only in Rust; `acacia-script-host` and `acacia-runtime` turn it on.
- `managed`: everything that talks to the C# host. Every domain `-ffi`
  crate and `acacia-scripting-ffi` turn it on.
- `dimension-2d` and `dimension-3d`: the 2D and 3D transform exports.
- `authoring`: `managed` for editor crates (`edge-feature-purity` tooling
  feature).

## Testing

- `src/tests/` mirrors the modules (`node_guard.rs` supplies test `NodeGuardHooks`);
  `benches/script_command_queue.rs` measures queue allocation. Steps:
  `breadth.acacia-scripting-core` (with `managed`, `dimension-2d`, `dimension-3d`),
  `isolation.engine-no-std-aarch64-check`, `isolation.scripting-core-default-lint`,
  `net.script-commands-native`, `net.script-commands-managed`, `net.managed-storage-release`,
  `net.script-dispatch`, `net.script-rpc-registry`, `formal.reachability.scripting-command-queue`.

## Entry points

- C exports under `ffi`, plus `acacia_error_get_last`,
  `acacia_error_take_refusal`, `acacia_error_clear`, `acacia_ffi_main_program_marker`,
  `acacia_managed_report_bootstrap_error` and
  `acacia_managed_report_play_load_error`.
- `domain_ffi_exports!`, `push_world_command`, `register_activity_observer`
  and `install_managed_play_hooks`.
