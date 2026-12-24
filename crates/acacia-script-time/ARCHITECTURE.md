# acacia-script-time

The script clock driver and the schedule set labels shared by the managed C#
host and native Rust scripts: fixed-step updates over the single
`acacia_app::Time` resource, managed timing snapshots, and the set names both
hosts order their systems by.

Package: `acacia-core`. Zone: runtime.

## Responsibilities

- Owns `TimeSnapshot` for managed callback dispatch and `install_script_time`,
  the one place that ensures `acacia_app::Time` exists and drives its
  fixed-step counters from `FixedTimestep`.
- Owns the set labels of the native script runners
  (`NATIVE_SCRIPTS_UPDATE_SET` and its siblings) and of the clock
  (`SCRIPT_TIME_SET`, `SCRIPT_FIXED_TIME_SET`).
- Holds no second clock resource: scripts read `acacia_app::Time` directly.

## Layout

| Module | Responsibility |
|---|---|
| `time` | `TimeSnapshot`; the `host-time` driver (`install_script_time`, `script_time_key`, `script_fixed_time_key`); `src/time/snapshot.rs` holds the `managed` thread-local snapshot |
| `schedule_sets` | The seven native script set labels: update, fixed, late and application-signal runners, and the three declared-access sets |

## Key types

- `TimeSnapshot`: copyable snapshot of scaled and unscaled delta and elapsed
  time, fixed delta, frame count, fixed tick count, fixed elapsed time and
  the `"game"` clock's scale and pause, captured from `acacia_app::Time` for
  managed callback dispatch.

## Flow

`install_script_time` inserts a default `acacia_app::Time` if none exists and
upserts two exclusive systems: `sync_fixed_delta_time` in `EarlyUpdate` under
`SCRIPT_TIME_SET` syncs `FixedTimestep.fixed_delta_secs` into `Time`, and
`advance_fixed_time` in `FixedUpdate` under `SCRIPT_FIXED_TIME_SET` advances
`Time`'s fixed tick count and fixed elapsed time through
`acacia_app::engine::TimeState`. The fixed set is ordered before
`NATIVE_SCRIPTS_FIXED_UPDATE_SET` and `NATIVE_SCRIPTS_DECLARED_FIXED_SET`.
During managed lifecycle dispatch `acacia-scripting-ffi` wraps the callback in
`with_script_time_snapshot`, and the managed time exports read
`script_time_snapshot` before the world. The scale and pause exports change
it with `set_script_time_snapshot`, and the scope gives back the snapshot as
the callback left it, for the phase to apply to `Time`.

## Invariants and decisions

1. `install_script_time` is idempotent: both hosts call it, and the
   keyed upsert under `script_time_key` and `script_fixed_time_key`
   replaces the node, so a build running C# and Rust scripts ticks the
   clock once per frame and once per fixed step.
2. A set label is a string the executor matches by value, so every crate
   that names one takes it from here.
3. The fixed timestep must be finite and positive; `advance_fixed_tick`
   asserts it.
4. `with_script_time_snapshot` restores the previous snapshot on drop, so
   a panicking callback leaves no snapshot behind; `set_script_time_snapshot`
   changes only the innermost scope's snapshot and does nothing outside one.

## Dependencies

- `acacia-app` (`Time` and `engine::TimeState`), `acacia-ecs` (resources,
  phases, schedule keys).
- Dependents: `acacia-scripting-core`, `acacia-scripting-ffi`,
  `acacia-script-host`, `acacia-script-cs`, `acacia-runtime`,
  `acacia-boot`, `acacia-net`, `acacia-tween` and the particle `-ffi`
  crates.

## Features

- `std` (default): builds with `std`; without it the crate is `no_std`.
- `host-time`: enables the driver (`install_script_time`).
- `managed`: the thread-local snapshot, for the managed time exports.

## Testing

- `src/tests/time/` and `src/tests/schedule_sets/`; the driver tests in
  `src/tests/time/driver_tests/` build an `App` and step it, and
  `src/tests/time/snapshot_tests/` (`managed`) test the snapshot scope.
- Steps: `breadth.acacia-script-time` (all features), `net.script-clock`
  (the `time::` tests), `isolation.engine-no-std-aarch64-check`.

## Entry points

- `install_script_time`, called by the managed host
  (`crates/acacia-scripting-ffi/src/plugin/schedule.rs`) and the native
  hosts (`crates/acacia-runtime/src/rust_scripts.rs`,
  `crates/acacia-boot/src/scripts.rs`).
