# acacia-acceptance-native-script-probe

A Rust `#[script]` type linked into the `acacia-acceptance` binary, whose
lifecycle callbacks record a trace the reviewed native-script scenarios
check.

Package: none. Zone: dev.

## Responsibilities

- Defines `LifecycleProbe`, which records attach, its first two updates
  and destroy into one process-global trace, and destroys its own entity
  on the second update.
- Exposes the trace through `reset`, `trace_len` and `trace_event`.
- Holds no scenario logic: the scenarios own the expected trace and its
  bound.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `LifecycleProbe` (`Awake`, `Update`, `OnDestroy`), the trace codes and the trace accessors |

## Key types

- `LifecycleProbe`: counts updates; an update past the second records the
  unexpected-update code (`u8::MAX`).

## Invariants and decisions

1. The trace is one process-global buffer, so a scenario resets it before
   each run.
2. The probe is an ordinary library: its script record reaches the
   registry through the linked records of the binary that links it, not
   through a loaded plugin manifest.
3. The trace codes (attach 1, updates 2 and 3, destroy 4) match the
   constants in
   `crates/acacia-acceptance/src/scenario/reviewed_native_scripts/fixture.rs`.

## Dependencies

- `acacia-script-rs` (`plugin`, `std`): the `script` macro and lifecycle
  traits.
- Dependents: `acacia-acceptance`.

## Testing

- No tests of its own. Steps:
  `breadth.acacia-acceptance-native-script-probe`, which only builds the
  crate and is printed without a runner kind (`ROWS_WITHOUT_TESTS`).
- The scenarios `runtime-native-script-lifecycle-001` and
  `runtime-native-attachment-retry-001` of `acacia-acceptance` exercise
  it.

## Entry points

- `LifecycleProbe`, registered as
  `acacia_acceptance_native_script_probe::LifecycleProbe`; `reset`,
  `trace_len`, `trace_event`.
