# acacia-module-files

Resolves where rustc finds a module's source file: a `mod` item, its
`#[path]` and an `include!`, against the directory and ownership of the
module that holds them. Tools that walk crate sources use it so their
module tree matches the compiler's.

Package: none. Zone: dev.

## Responsibilities

- Owns rustc's module-file rules: a flat name.rs against name/mod.rs, the
  submodule directory of a non-mod-rs file, inline modules, `#[path]` on
  inline and out-of-line modules, `mod` items inside blocks, and
  `include!` resolving against the including file's own directory.
- Reports what a syntax walk cannot resolve instead of guessing: a
  `#[path]` set through `cfg_attr`, a `mod name;` that matches both files
  or neither, and module wiring hidden inside a macro's tokens.
- Reads no files. The caller passes an `exists` predicate, so the crate
  works on a real checkout and on in-memory trees alike.
- Depends on `syn`, `thiserror` and no workspace crate: it is in the utility set
  of `acacia-dev-policy`'s `ci_tools_do_not_link_engine_crates`, which
  allows a utility no workspace dependency.

## Layout

| Module | Responsibility |
|---|---|
| crate root (`src/lib.rs`) | `ModuleContext`, `Declaration`, `DeclaredModule`, `ModuleDeclareError` and the free helpers |

## Key types

- `ModuleContext`: the directory a module's items resolve `mod` and
  `#[path]` against, whether it is a non-mod-rs file (whose submodules live
  in `<dir>/<name>/`) and whether it is inside a block.
  `ModuleContext::mod_rs` starts a crate root, a `mod.rs`, a file a
  `#[path]` loads or a file an `include!` splices; `block` enters a block.
- `ModuleContext::declare`: resolves one `ItemMod` to a `Declaration`,
  which holds its `#[path]` literal and a `DeclaredModule`: `Inline` with
  the context its items resolve in, or `File` with the path and context.
- `included_file`, `is_include`, `aliases_include`: the literal and file of
  an `include!` by any path that names it (`include`, `std::include`,
  `core::include`), and whether a `use` renames `include`.
- `hidden_wiring` and `macro_attributes`: an `include!`, `#[path]` or
  out-of-line `mod name;` inside a macro body, and the attributes inside a
  macro's tokens, which only expansion places.
- `is_ident`: an attribute or cfg name, raw or not.

## Invariants and decisions

1. The first `#[path]` wins, as in rustc; a non-literal `path` value is an
   error.
2. An `include!` of a computed path (`concat!`, `env!`) resolves to `None`:
   it splices build output, which is not source.
3. Paths are normalized lexically (`.` dropped, `..` pops), never through
   the file system, so results do not depend on symlinks or the current
   directory.

## Dependencies

- External: `syn` with `full`, `thiserror`.
- Dependents: `acacia-dev-catalog` (`source_modules` and the
  `cargo_inventory` walks that find test sites, feature gates and item
  macros) and `acacia-vfx` (a dev-dependency for the `api_snapshot`
  crate walk).

## Testing

- Unit tests in `src/tests/lib/mod.rs` resolve declarations against
  in-memory file sets.
- Steps: `breadth.acacia-module-files`.

## Entry points

- `ModuleContext::mod_rs`, `ModuleContext::declare`, `included_file`,
  `hidden_wiring`.
