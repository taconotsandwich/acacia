---
name: acacia-api
description: Naming rules for Acacia's public API - one name per concept in Rust and C#, the twin mapping and pairing rules, script modules, C# asset handle names, C# overloads and their Rust twins, acronyms, 2D and 3D suffixes, C# files and namespaces, error variant names, C ABI symbol spelling, renames without aliases, and the naming checker. Use before adding, renaming or reviewing a public Rust item, C# member, bindgen descriptor or C ABI export, and when writing the API section of a system's design.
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
   An item that deliberately has no Rust twin carries
   `[NoRustTwin("reason")]` in C#, and the reason says why. A Rust script
   item that deliberately has no C# twin is declared in C# too, with
   `[assembly: NoCSharpTwin("rust_crate::Item", "reason")]` in the assembly
   that would hold the twin: the crate name with underscores, `::`, then the
   item as the twin check names it (`acacia_ui_api::UIRect::from_points`).
   Both attributes are internal to each script-facing assembly, so games
   never see them. Rust has no such marker.
3. When a name is a keyword in one language, both languages take the new
   name. Rust `move` is reserved, so the member is `move_by` in Rust and
   `MoveBy` in C#.
4. Interop types (the `Ffi*` structs in `crates/acacia-bindgen/api/*.toml`,
   `NativeMethods`) are not the public API. Scripts never name them.
5. A C# class that derives from `Asset` stands for one Rust asset type. Its
   name is that type's name with `Asset` added last, after any dimension
   suffix: Rust `TerrainData` and C# `TerrainDataAsset`, Rust `Tileset3D`
   and C# `Tileset3DAsset`. The suffix keeps an asset apart from a runtime
   object of the same kind, such as a texture a script creates. One stated
   exception: Rust `AcaciaRenderPipelineAsset` is the asset's data and keeps
   the C# name, since `AcaciaRenderPipeline` names the pipeline itself, in Rust
   and in C#, not its asset.
6. C# keeps its overloads. Rust has none, so each C# overload that does more
   than fill in a default gets a Rust twin of its own: the C# name followed
   by the words that tell it apart. `Options.Reset<T>(fieldName)` is
   `reset_field`, `Animator3D.Set(AnimationFloat, value)` is `set_float`,
   and `Physics2D.Raycast` into a span of hits is `raycast_all`. An overload
   that only fills in a default (the default world, an optional argument) is
   the same member as the one it calls and has no twin of its own. An overload
   that only unpacks a struct into another overload's arguments (`Plane` into
   point and normal, `Ray` into origin and direction) is also the same member
   and has no twin. When the overload it calls is not public, it is the only
   public form of the member and carries the twin itself.
7. Each language keeps its own idiom for these, and they count as twins:
   - a C# interface `IThing` and a Rust trait `Thing`;
   - C# `TryX(out value)` and a Rust `x()` that returns `Option` or `Result`;
   - a C# data constructor and a Rust struct literal: the Rust struct has no
     `new`, and its public fields are the constructor's parameters;
   - C# `XException` and Rust `XError` for the same subject;
   - a Rust free function or constant and a public static member of the C#
     static class named after the Rust module or crate;
   - a C# `XAttribute` and a Rust helper attribute listed in a derive
     macro's `attributes(...)`, such as `net_serializable` and
     `INetSerializable`;
   - a Rust enum whose variants carry data is a C# closed union: an
     abstract type with its public sealed variants nested inside it. A
     variant is also a static factory or property of the C# type that
     returns the type (`Ease.Linear`), or a subclass named with the
     variant's words inside the type's name (`BoxCollider2D` for `Box` of
     `Collider2D`);
   - a Rust struct of public fields and a C# type with a parameterless
     constructor and one settable member per field;
   - a Rust set of bit constants with `bits`, `contains` and `from_bits` and a
     C# `[Flags]` enum: the constants pair with the members, and the
     bit methods need no twin;
   - Rust `name`, `as_str` and `from_name` on an enum need no C# twin, since
     C# has `ToString` and `Enum.Parse`;
   - a C# exception's `Error` property and the Rust `XError` it carries.
8. These pairs count as twins too: a C# property `X` and Rust `x`,
   `get_x` or `is_x`, with `set_x` when the setter is public; Rust `x` and
   `x_mut` and the one C# member `X`; a Rust builder method `with_<field>`
   and the C# property `<Field>`; C# `IsX` and Rust `x()`; C# `Count` and
   Rust `len()`; Rust `new` and a public C# constructor, also one that
   only chains to a non-public constructor. Rust `Enum::ALL` needs no C#
   twin, since C# has `Enum.GetValues`. `TryFindPath` and `find_path` are
   not a pair: an operation's `Try` form is the same member only through
   rule 7. Rust `identity()` and `empty()` pair with a C# static
   `Identity` and `Empty` by name. Members pair by name only when both
   belong to the type or both to a value: a Rust constant or associated
   function pairs with a C# static member, a field or `self` method with
   an instance member. A member of a C# static class pairs with either,
   since the class stands for a Rust resource.
9. These conventions pair members of twin types whose names differ. The
   twin check holds them in one table, and pairs a row only when both
   forms exist, the C# one with the shape the row names:
   - Rust `NIL` or `nil()` and a C# static `Empty` of the type, and Rust
     `is_nil` and C# `IsEmpty`: a uuid's nil value is C# `Guid.Empty`;
   - a Rust sentinel `INVALID` and the C# `IsValid` property, inverted:
     the sentinel is the C# value whose `IsValid` is false;
   - a Rust accessor `as_<x>()` and the C# property `<X>Value`, such as
     `as_bool` and `BoolValue`;
   - the Rust words `vec2`, `vec3`, `vec4` and `quat` and the C# words
     `Vector2`, `Vector3`, `Vector4` and `Quaternion` anywhere in a member
     name: `vec3` and the factory `Vector3`, `as_vec3` and `Vector3Value`.
10. The Rust script API is what a crate exports from its `pub mod script`,
    plus the public members of the types it exports. A crate opts in by
    declaring the module. The module names each item with an explicit
    `pub use` of the path that defines it, never a glob. A Rust type that no
    script module exports is not script API, and its name can change without
    breaking games.

## Acronyms

In type and member names, in Rust and C# alike, an acronym of three or more
letters is written as a word, `Gpu`, `Vca`, `Http`, `Rgba`, and a
two-letter acronym is all upper case, `UI`, `IK`, `IO`: `AsyncGpuReadback`,
`AudioVca`, `UIEvent`, `IKSolve`. Rust `snake_case` and constant names
follow Rust casing whatever words they hold.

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
   `acacia-navigation3d`, `acacia_particle_system2d_emit`. Rust functions and
   methods write it as a word of its own, `_2d` and `_3d`:
   `Zones::query_2d` is the twin of C# `Zones.Query2D`.

## C ABI symbols

Symbols are `acacia_<domain>_<operation>`, with the dimension attached to
the domain word (`<domain>2d_`, `<domain>3d_`) when rule 1 of the suffixes
gives the concept one.

Which crate a package's API and exports live in is a placement rule: see
"Where package code lives" in the acacia-change skill
(`.agents/skills/acacia-change/SKILL.md`).

## C# files and namespaces

1. An authored C# file under `dotnet/` declares the namespace of its folder
   path, with `/` read as `.`. A file that another assembly links in, such as
   `Engine/EditorIcons.cs`, may switch its namespace with `#if` for that
   assembly, as long as one branch keeps the folder namespace.
2. A file holds one top-level type, named after the file: `Foo<T>` lives in
   `Foo.cs`, and `Foo` and `Foo<T>` share it. A partial type's other parts
   live beside it as `Foo.<Part>.cs`, each holding only that type.
3. A nested type is never public, with two exceptions. A closed union's
   variants are public sealed types nested in their abstract base. A
   collection's `Enumerator`, `KeyCollection` and `ValueCollection` and an
   awaitable's `Awaiter` nest the way the .NET collections nest them. Any
   other public type gets its own file.

## Error variants

An error variant says which step or what failed, not that something failed.
These names are vague and not allowed on a Rust error enum: `Call`,
`CommandFailed`, `Editor`, `Error`, `Failed`, `Invoke`, `Load`, `Lookup`,
`Managed`, `Message`, `Other`, `Refused`, `Rust`, `Source`.

## Renames

A rename that these rules force is made outright. Don't keep the old name,
an alias, a forwarding item, `#[deprecated]` or `[Obsolete]`: the engine is
in alpha now, so its API changes without a migration path. Every caller,
test, descriptor, binding and snapshot moves to the new name in the same
commit.

## Designing a system's API

When a system is designed or redesigned, its API document lists every public
item with its Rust name and its C# name side by side. The document is
checked against these rules item by item.

## Checks

- `just check bindgen` proves the generated C#, `NativeMethods.g.cs` and
  `ffi_retain.rs` match the descriptors byte for byte. Change a public name in
  its descriptor and regenerate; never edit generated output by hand.
- API snapshots such as `dotnet/Acacia/Engine/Tests/ApiSnapshots/*.api.txt`
  change only in the commit that changes the API on purpose, and that
  commit's message names the change.
- The naming checker enforces these rules.
  - `just lint dotnet-naming` builds each script-facing assembly with the
    Acacia analyzers (`ACAAPI001`-`ACAAPI014`). These cover asset handle
    names, acronyms and dimensions, namespaces, file layout, nested types,
    `[Obsolete]`, the Rust/C# twins and the `[NoRustTwin]` and `[NoCSharpTwin]`
    reasons and entries.
  - `naming-policy -- check`, run as `cargo run --locked -p acacia-dev-policy
    --bin naming-policy -- check`, covers Rust acronyms, C ABI spelling, 2D
    and 3D crate and module names, `#[deprecated]`, and vague error variants.
  - The twin check reads `.config/rust-public-api.tsv`, the checked-in list
    of the Rust public API. A change to a Rust public item regenerates it with
    `naming-policy -- rust-public-api --write`; `--check` proves it fresh.
  - None of these is a verifier step. A change to a public name runs them
    before its commit (the acacia-verify skill). A change to the checker
    itself runs `dotnet test
    dotnet/Acacia/Analyzers/Tests/Acacia.Analyzers.Tests.csproj` and
    `cargo test -p acacia-dev-policy`.
- A missing twin is a warning and never fails a build. Every other naming
  finding is an error: two names for one item, acronym or dimension spelling,
  namespace, file layout, a public nested type, a `[NoRustTwin]` or
  `[NoCSharpTwin]` without a reason, and a `[NoCSharpTwin]` that names no Rust
  item of its assembly, names an item that has a C# twin, or lists a path
  twice.
