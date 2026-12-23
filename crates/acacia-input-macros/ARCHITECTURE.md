# acacia-input-macros

The `#[controls]` attribute: typed Rust action handles generated at
compile time from an input asset, with the ids the runtime gives the same
asset.

Package: `acacia-input`. Zone: runtime.

## Responsibilities

- On a unit struct without generics, reads an input asset and its layout
  files at compile time, checks every binding path, and emits typed
  handles and fixed-step frames that expand to `acacia-input`'s `__private`
  paths: `::<facade>::__private::input` in a crate that names the `acacia`
  facade in its `[dependencies]` (or is the facade), `::acacia_input::__private`
  in any other, by `acacia-macro-paths`' `private_root`.

## Layout

| Module | Responsibility |
|---|---|
| `lib.rs` | The `controls` attribute and its arguments: an asset path, then optional `layouts = [...]` |
| `asset` | `BUILTIN_LAYOUTS`, `Layouts`, `read_maps` and the id hash |
| `emit` | `expand`: one constant per map on the struct, a module of handle and frame types, each naming the `__private` root |

## Key types

- `Layouts`: the controls binding paths may name, from the built-in
  layouts plus the files listed in `layouts = [...]`.
- `ValueKind`: what an action reads, choosing its `InputAction` type and
  its field in the map's `InputMapFrame`.
- `Action::value_type`: the value type the action declares, its kind as
  `InputValueKind::ffi_kind` numbers it and its name as C# names it, which
  the handle's `InputValueType` carries.

## Invariants and decisions

1. Paths are relative to the attribute's file (`Span::local_file`). The
   expansion names every file it read in `include_bytes!`, so editing the
   asset or a layout rebuilds the crate that uses it.
2. Ids are xxh64 with seed 0 of the map key (its `id`, else its name) and
   the action key (its `id`, else "map key/action name"), matching
   `ActionId::from_key` and `MapId::from_key`. An empty key or a zero hash
   is a compile error.
3. Every binding path and composite part must name a control that a
   built-in layout or a listed `InputDeviceLayoutAsset` file declares.
4. A map with an untyped pass-through action gets no fixed-step frame.
5. The built-in layouts are the files in `crates/acacia-input/layouts/`,
   read with `include_str!`, so both crates read one set of files.
6. The facade rule is `acacia-macro-paths`', shared with every engine macro,
   so a game reaches `#[controls]` the way it reaches the others.

## Dependencies

- `acacia-macro-paths`, `syn`, `quote`, `proc-macro2`, `toml`,
  `xxhash-rust`. Dependent: `acacia-input` under `action-maps`, so this
  crate must not depend on it.

## Testing

- `src/tests/asset.rs` checks layout file typing; compile-fail cases are in
  `crates/acacia-input/tests/controls_diagnostics.rs`, and the `acacia`
  facade's input controls probe expands the attribute through the facade.
- Steps: `breadth.acacia-input-macros`,
  `quality.input-controls-diagnostics`.

## Entry points

- `controls`, re-exported as `acacia_input::script::controls` and, through
  the facade, `acacia::input::controls`.
