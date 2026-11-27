---
name: acacia-api
description: Naming rules for Acacia's public API - one name per concept in Rust and C#, 2D and 3D suffixes, C ABI symbol spelling, and renames without aliases. Use before adding, renaming or reviewing a public Rust item, C# member, bindgen descriptor or C ABI export, and when writing the API section of a system's design.
---

# Designing the public API

Scripts see one engine, whether they are written in Rust or C#. These rules
keep the two languages, and the C ABI under them, saying the same thing.

## One name per concept, in both languages

1. A public concept has the same name in Rust and C#. Only each language's
   case convention differs: Rust `snake_case` functions, fields and modules
   and `PascalCase` types; C# `PascalCase` types and members. Same words, in
   the same order.
2. A public member that exists in one language exists in the other, under
   the same name. A C#-only member gets a Rust twin, and the other way round.
3. When a name is a keyword in one language, both languages take the new
   name. Rust `move` is reserved, so the member is `move_by` in Rust and
   `MoveBy` in C#.
4. Interop types (the `Ffi*` structs in `crates/acacia-bindgen/api/*.toml`,
   `NativeMethods`) are not the public API. Scripts never name them.

## 2D and 3D suffixes

1. A concept gets a dimension suffix only when it exists in both dimensions,
   and then both forms get one: `Zone2D` and `Zone3D`, never `Zone` and
   `Zone3D`.
2. A concept that exists in one dimension only gets no suffix: `Mesh`, not
   `Mesh3D`.
3. A concept the two dimensions share gets no suffix either: one type that
   serves both is neither 2D nor 3D.
4. Types spell it `2D` and `3D`. Modules, crates and C ABI symbols attach it
   to the domain word in lower case, with no separator: `zone2d`,
   `acacia-navigation3d`, `acacia_particle_system2d_emit`.

## C ABI symbols

Symbols are `acacia_<domain>_<operation>`, with the dimension attached to
the domain word (`<domain>2d_`, `<domain>3d_`) when rule 1 of the suffixes
gives the concept one.

Which crate a package's API and exports live in is a placement rule: see
"Where package code lives" in the acacia-change skill
(`.agents/skills/acacia-change/SKILL.md`).

## Renames

A rename that these rules force is made outright. Don't keep the old name,
an alias, a forwarding item, `#[deprecated]` or `[Obsolete]`: the engine is
in alpha now, so its API changes without a migration path. Every caller,
test, descriptor, binding and snapshot moves to the new name in the same
commit.

## Designing a system's API

When a system is designed or redesigned, its API document lists every public
item with its Rust name and its C# name side by side, and the user approves
it before code is written. The document is checked against these rules item
by item.

## Checks

- `just check bindgen` proves the generated C#, `NativeMethods.g.cs` and
  `ffi_retain.rs` match the descriptors byte for byte. Change a public name in
  its descriptor and regenerate; never edit generated output by hand.
- API snapshots such as `dotnet/Acacia/Engine/Tests/ApiSnapshots/*.api.txt`
  change only in the commit that changes the API on purpose, and that
  commit's message names the change.
