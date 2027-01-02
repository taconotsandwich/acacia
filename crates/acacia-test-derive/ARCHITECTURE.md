# acacia-test-derive

The attribute macros behind Rust project tests: `#[acacia_test]` registers
a test case struct for discovery, and `#[before_each]` and `#[after_each]`
mark its hooks. `acacia-test` re-exports them with its `native` feature,
and a game names them as `acacia::testing`.

Package: none. Zone: runtime.

## Responsibilities

- Turns a test case struct and its `#[test_case(...)]` and `#[covers(...)]`
  attributes into one `TestRegistration` per case in
  `TEST_REGISTRATIONS`, a `linkme` distributed slice of `acacia-test`.
- Checks the metadata at compile time: known option names
  (`fixture`, `host`, `plan`, `instance`, `presentation`, `requires`,
  `frame_delta`, `fixed_delta`, `max_frames`, `timeout_milliseconds`,
  `max_instances`, `tags`), no duplicates, non-empty case names, case parameters that name a field.
- Holds no runtime code; everything it emits names `acacia_test::__private`
  as the expanded crate reaches it, which `acacia-macro-paths` chooses:
  `acacia::__private::testing` in a crate that names the facade (a game,
  which turns on the facade's `test-harness`), `::acacia_test::__private`
  in any other.

## Layout

| Module | Responsibility |
|---|---|
| crate root (`src/lib.rs`) | The three attributes, `test_api` (the root expansions name) and `expand`, which emits the registrations |
| `parse` | `Options` (the `#[acacia_test(...)]` arguments), `Case` (one `#[test_case]`) and the constant-expression check |

## Key types

- `Options`: the `#[acacia_test(...)]` arguments; `emit` writes each into
  the case's `TestOptions`.
- `Case`: one `#[test_case("name", field = value, ...)]`, its name and
  field values.

## Flow

`expand` strips the `test_case` and `covers` attributes from the struct
and emits, per case, a builder function and a `static` in
`TEST_REGISTRATIONS`. The builder fills `TestOptions` from the arguments,
records the case parameters as JSON through
`__private::parameter`, builds the descriptor with
`registration_descriptor` (id `module_path::Struct[case]`) and a `create`
function that starts from `Default` and sets the case fields. The hook
attributes only rename the function to `before_each` or `after_each`, so it
overrides that `ScriptTest` method.

## Invariants and decisions

1. Discovery never runs authored code. Every option and parameter value
   must be a literal, a named constant, an array, a reference, a negation
   or `Some(..)` of those, and is evaluated in a `const` block; a call,
   block, method or closure is a compile error. A case struct is built
   only when its test is selected.
2. Test cases are concrete types: generics are rejected, and parameterized
   cases need named fields.

## Dependencies

- `acacia-macro-paths`; external: `syn`, `quote`, `proc-macro2`.
- Dependent: `acacia-test` (optional, its `native` feature).

## Testing

- Unit tests in `src/tests/mod.rs` parse options and cases and check the
  rejections. The macros' output runs in
  `crates/acacia-test/src/tests/native/attributes.rs`.
- Steps: `fast.test-framework-derive` (lib tests) and
  `fast.test-framework-derive-docs` (doc tests).

## Entry points

- `#[acacia_test]`, `#[before_each]`, `#[after_each]`, used through
  `acacia::testing` or `acacia_test::{acacia_test, before_each, after_each}`.
