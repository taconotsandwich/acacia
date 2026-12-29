# acacia-script-rs

The crate a game links to write Rust scripts: the author-facing `script`
module and the macros that register a script. The runtime that attaches and
runs scripts is `acacia-script-host`; a game never names it.

Package: `acacia-core`. Zone: runtime.

## Responsibilities

- Owns the game-facing surface, one explicit `pub use` per item: `script`
  re-exports the lifecycle traits, `ScriptCtx` and its handles, `Behavior`,
  `Profiler`, `NodeId` and the macros (`plugin` only). The editor
  attributes are `acacia-editor-rs`'s, as the editor is not game code. A
  script names an editor icon by its string, as C# does, so `EditorIcons`
  is in `__private` only, for the default icon the derive output names.
- Owns `#[doc(hidden)] __private`, the one module the derive output names
  (`acacia-script-rs-derive`, `acacia-net-derive`): the record types, the
  thunk and slot helpers, the linkme slices and `linkme` itself, re-exported
  from `acacia-script-host`. A linkme slice registered through the
  re-exported path is the host crate's single slice.
- Holds no logic, no `unsafe` code (`#![forbid(unsafe_code)]`), and builds
  without `std`.

## Layout

| Module | Responsibility |
|---|---|
| `script` (`src/script.rs`) | What game code names: traits, context types, macros |
| `__private` (`src/lib.rs`) | What expansions name; `plugin` only |
| `tests/` | `plugin`, `integration`, `data_only`, `behavior_plugin` test binaries over the macros, `plugin` also over `ScriptHarness`; `scripting_diagnostics`, a `trybuild` suite over `tests/fixtures/scripting/` |

## Key types

- `script`: `Update` and the other lifecycle traits, `ScriptCtx`,
  `ResourceSet` (the tuples `ScriptCtx::resources_mut` lends), `Behavior`,
  `Events`, `World`, `ReparentMode`, `Application`, `Debug`, `NodeId`,
  `NodeIdParseError`, `NodePath`, `NodePathError`, `Options`, `OptionsType`,
  `ProjectSettings`, `ProjectSettingsType`, `SaveSystem`, `AssetError`,
  `DataError`, `OpenUrlError`, `Profiler`, `Time`, and the macros.
  `OptionsType` and `ProjectSettingsType` bound `Options` and `ProjectSettings`
  calls at compile time via `#[options]` and `#[project_settings("key")]`.
- `__private`: the names the derive output expands to; not a public API.

## Invariants and decisions

1. Nothing else is public: a new game-facing item joins `script` by an
   explicit `pub use`; engine crates name `acacia-script-host` instead.
   `ScriptHarness`, which game tests name, is `acacia::testing`'s, through
   `acacia-test`.
2. The macro tests live here because the host crate cannot dev-depend on
   this one (a cycle); the host's own tests use its `plugin` feature.
3. `plugin` (default) forwards `acacia-script-host/plugin` and adds
   `acacia-script-rs-derive`: it compiles the record slices, so exactly one
   image in a process links it. An engine host that loads plugins links
   `acacia-script-host` without it.
4. `std`, `ui`, `replication`, `profiler`, `assets`, `node-components`,
   `dimension-2d` and `dimension-3d` forward to the same-named host
   feature; none adds code here.

## Dependencies

- `acacia-app`, `acacia-script-host`, `acacia-script-rs-derive` (`plugin`),
  `acacia-api-desc` (`EditorIcons` in `__private`).
- Dependents: games and project script crates, `acacia-runtime` through
  `scripting-rs` (its tests use the macros), the editor crates whose
  windows are Rust scripts, `acacia-boot-linkcheck`, and the test
  suites of crates that use the macros.

## Testing

- The crate-level `Spinner` example in `src/lib.rs` is a doc test that
  compiles against the default features; `fast.script-rs-doc-tests` runs it.
- A dev-dependency turns `acacia-script-host`'s `test-harness` on for
  every test build, so the `plugin` binary drives its own `#[script]`
  types through `ScriptHarness::new`, declared ones over their views.
- Steps: `fast.script-rs-tests`, `fast.script-rs-parallel-tests`,
  `fast.script-rs-doc-tests`,
  `fast.coroutines-sequential-registration`,
  `fast.coroutines-parallel-registration`, `quality.scripting-diagnostics`
  and `net.native-script-field-codec`, which runs
  `native_fields_round_trip_through_the_canonical_script_codec`.

## Entry points

- Macros `script`, `data`, `script_methods`, `serializable`, `options`,
  `project_settings`, `inspector_attribute` through `script`.
