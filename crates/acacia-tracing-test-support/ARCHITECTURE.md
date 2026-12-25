# acacia-tracing-test-support

How a test captures what the code under test logs, while other tests of the
same binary run on other threads.

Package: none. Zone: dev.

## Responsibilities

- Sets a test's own `tracing` subscriber for its thread, so that no other
  test's thread can hide an event from it.
- Holds no subscriber or layer: each test brings the one that keeps what it
  asserts on.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `with_subscriber` for a closure, `set_subscriber` for the life of a guard |

## Key types

None of its own. `set_subscriber` returns `tracing`'s `DefaultGuard`.

## Invariants and decisions

1. A second, idle subscriber lives as long as the process. While only one
   exists, `tracing` keeps the first answer to whether an event is wanted
   for every thread, and a thread that captures nothing answers no. The idle
   one is no thread's default and not the global one, so no event reaches it.
2. `clippy.toml` bans `tracing::subscriber::with_default` and `set_default`,
   which set a subscriber without the idle one. Handing a thread the
   subscriber of another with `tracing::dispatcher::with_default` stays
   allowed: it adds none.
3. It depends on `tracing` alone, so that any crate can use it in its tests
   without a dependency cycle.

## Dependencies

- `tracing`. No workspace crate.
- Dependents (dev only): the crates whose tests read logs.

## Testing

- `src/tests/mod.rs`: an event a thread without a subscriber reaches first is
  still captured, and a guard ends the capture.
- Step: `breadth.acacia-tracing-test-support`.

## Entry points

None.
