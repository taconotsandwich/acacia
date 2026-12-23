# acacia-macro-paths

The path an engine proc macro's expansion takes to the engine crate it
names: through the `acacia` facade in a crate that depends on it, through
the engine crate itself in any other.

Package: none. Zone: runtime.

## Responsibilities

- Owns the one reading of the expanded crate's `Cargo.toml` that tells
  whether it names the facade and under which name, for every engine macro
  crate (`acacia-script-rs-derive`, `acacia-net-derive`, `acacia-derive`,
  `acacia-test-derive`, `acacia-input-macros`).
- Builds the root an expansion names: `::<facade>::__private::<module>` or
  `::<engine crate>::__private`.
- Generates no code of its own and holds no `unsafe` code
  (`#![forbid(unsafe_code)]`).

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `private_root`, `private_root_for`, `expanded_crate_facade` and `facade_name` |

## Key types

- `facade_name`: the crate name a manifest gives the facade, or `None`.
- `private_root`: the root for the crate being expanded, from the
  `Cargo.toml` in `CARGO_MANIFEST_DIR`; `private_root_for` takes the facade
  name instead, for tests.

## Invariants and decisions

1. A crate names the facade when it is the facade (`[package] name =
   "acacia"`) or a `[dependencies]` table, its own or a `[target.*]` one,
   has an entry for it: the key `acacia`, or any key whose `package` is
   `acacia`. A renamed dependency expands under its key, with `-` read as
   `_`, the name Cargo gives the crate.
2. Dev and build dependencies do not count: the crate's own code cannot
   name them, so its expansions go through the engine crates.
3. The manifest is parsed as TOML; one that does not parse names no facade.

## Dependencies

- No workspace crates. External: `proc-macro2`, `quote`, `toml`.
- `acacia-ui-api` reaches it through `acacia-ecs` and `acacia-derive`, and
  `dependency_contract` (`ui_api_depends_only_on_shared_descriptors`)
  limits that crate's first-party closure to a set that includes this
  crate, so a first-party dependency here breaks that check.
- Dependents: `acacia-script-rs-derive`, `acacia-net-derive`, `acacia-derive`,
  `acacia-test-derive`, `acacia-input-macros`.

## Testing

- `src/tests/mod.rs`: the facade, renamed, target and non-facade
  manifests, and the roots built from each.
- Step: `breadth.acacia-macro-paths`.

## Entry points

- `private_root`, called from the `ToTokens` impls of each macro crate's
  `paths` module, from `acacia-test-derive`'s `test_api` and from
  `acacia-input-macros`' `emit`.
