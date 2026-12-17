# acacia-script-time

The script clock and the schedule set labels shared by the managed C#
host and native Rust scripts: one `TimeResource` that mirrors the engine
clock, and the set names both hosts order their systems by.

Package: `acacia-core`. Zone: runtime.

## Responsibilities

- Owns `TimeResource`, the clock every scripting host hands its scripts,
  and `install_script_time`, the one place that inserts and ticks it.
- Owns the set labels of the native script runners
  (`NATIVE_SCRIPTS_UPDATE_SET` and its siblings) and of the clock
  (`SCRIPT_TIME_SET`, `SCRIPT_FIXED_TIME_SET`).
- Holds no second clock: `TimeResource` only mirrors `acacia_app::Time`
  and `FixedTimestep`.

## Layout

| Module | Responsibility |
|---|---|
| `time` | `TimeResource`; the `host-time` driver (`install_script_time`, `script_time_key`, `script_fixed_time_key`); `src/time/snapshot.rs` holds the `managed` thread-local snapshot |
| `schedule_sets` | The seven native script set labels: update, fixed, late and application-signal runners, and the three declared-access sets |

## Key types

- `TimeResource`: scaled and unscaled delta and elapsed time, the fixed
  delta, frame count, fixed tick count and fixed elapsed time. A native
  script reads it as a resource; the managed host reads it through the
  time exports in `acacia-scripting-core`.

## Flow

`install_script_time` inserts a default `TimeResource` if none exists and
upserts two exclusive systems: `mirror_engine_time` in `EarlyUpdate`
under `SCRIPT_TIME_SET` copies the game and real clocks of
`acacia_app::Time`, and `advance_fixed_time` in `FixedUpdate` under
`SCRIPT_FIXED_TIME_SET` advances the fixed tick and elapsed time. The
fixed set is ordered before `NATIVE_SCRIPTS_FIXED_UPDATE_SET` and
`NATIVE_SCRIPTS_DECLARED_FIXED_SET`. During managed lifecycle dispatch
`acacia-scripting-ffi` wraps the callback in `with_script_time_snapshot`,
and the managed time exports read `script_time_snapshot` before the
world.

## Invariants and decisions

1. `install_script_time` is idempotent: both hosts call it, and the
   keyed upsert under `script_time_key` and `script_fixed_time_key`
   replaces the node, so a build running C# and Rust scripts ticks the
   clock once per frame and once per fixed step.
2. A set label is a string the executor matches by value, so every crate
   that names one takes it from here.
3. The fixed timestep must be finite and positive; `advance_fixed_time`
   asserts it.
4. `with_script_time_snapshot` restores the previous snapshot on drop, so
   a panicking callback leaves no snapshot behind.

## Dependencies

- `acacia-ecs` (resources, phases, schedule keys); `acacia-app` with
  `host-time`.
- Dependents: `acacia-scripting-core`, `acacia-scripting-ffi`,
  `acacia-script-host`, `acacia-script-cs`, `acacia-runtime`,
  `acacia-boot`, `acacia-net`, `acacia-tween` and the particle `-ffi`
  crates.

## Features

- `std` (default): builds with `std`; without it the crate is `no_std`.
- `host-time`: the driver (`install_script_time`), which needs
  `acacia-app`. `acacia-scripting-core` turns it on with `managed`, and
  `acacia-scripting-ffi` always.
- `managed`: the thread-local snapshot, for the managed time exports.

## Testing

- `src/tests/time/` and `src/tests/schedule_sets/`; the driver tests in
  `src/tests/time/driver_tests/` build an `App` and step it.
- Steps: `breadth.acacia-script-time` (all features), `net.script-clock`
  (the `time::` tests), `isolation.engine-no-std-aarch64-check`.

## Entry points

- `install_script_time`, called by the managed host
  (`crates/acacia-scripting-ffi/src/plugin/schedule.rs`) and the native
  hosts (`crates/acacia-runtime/src/rust_scripts.rs`,
  `crates/acacia-boot/src/scripts.rs`).
