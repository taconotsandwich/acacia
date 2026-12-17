# acacia-dev-docs

The `just docs` binary: it generates the engine API site under `docs/`,
one page per public C# type, Rust item, and HTML or CSS name the UI
system accepts, then builds it with mdBook.

Package: `acacia-ui`. Zone: dev.

## Responsibilities

- Reads what the API is from the code, never from a list: the
  `Acacia.Engine` assembly through DocFX, rustdoc's JSON for the crates
  of the `acacia` facade and `acacia-script-rs`, and the UI authoring
  manifest.
- Writes only generated files under `docs/src`, and replaces only its
  api folder.
- Decides what a page says in one place, `pages::render_page`.

## Layout

| Module | Responsibility |
|---|---|
| `docs` | `Language`, `Entry`, `Content`, `Section`, `Member`, `NameList`, `Anchors`, `site_link`; the mdBook pin check and the run |
| `docs::csharp` | Builds `dotnet/Acacia/Engine/Acacia.Engine.csproj` in the player configuration, runs `docfx metadata`, reads its YAML (`csharp::model`) and plans type pages (`csharp::members`) |
| `docs::rust` | Runs `cargo doc` with JSON output for the facade's path dependencies, walks each crate from its root (`rust::model`, `rust::members`) and prints declarations (`rust::signature`) |
| `docs::ui` | Pages for the elements, attributes, properties and selectors in `ui_authoring_manifest` |
| `docs::markdown` | Fits doc text to its page: shifts headings, labels Rust fences, rewrites intra-doc links |
| `docs::pages` | `write_site`: entry, group and language pages, the sidebar, page-collision checks |

## Key types

- `Entry`: one public API and its page: language, group (namespace,
  crate or UI surface), name, kind, path and `Content`.
- `Content`: signature, doc text, member `Section`s and `NameList`s; an
  empty part is left off the page.
- `Anchors`: unique member anchors per page; later overloads take a
  counter.

## Flow

1. `docs` refuses any argument, then checks `mdbook --version` against
   the `PINS.mdbook` pin before the slow inventories.
2. `csharp::entries`, `rust::entries` and `ui::entries` each return
   `Entry` values, working in acacia-dev/docs under the cargo target
   folder.
3. Each language plans every page's members and anchors before writing
   any doc text, because doc links point at members of other pages.
4. `pages::write_site` sorts entries, rejects two paths that fold to one
   page, replaces the api folder under `docs/src` and writes the sidebar
   (`SUMMARY.md`); `mdbook build docs` builds the site.

## Invariants and decisions

1. Rust items come from the facade's manifest, so a crate added to
   `acacia` needs no edit here; the walk is breadth first, so an item is
   listed at its shortest path. The script crate is assembled from other
   crates' items, so its `use`s are followed into the crates it depends on
   (and theirs), whose JSON is read only for that; a `use` no such crate
   defines fails the build.
2. `RUSTDOC_FORMAT_VERSION` is checked before the rest of the JSON, and
   `rust::model` and `csharp::model` spell out every shape they accept,
   so a format change fails the build instead of dropping members.
3. The C# assembly builds with `AcaciaEditor=false` into its own
   artifacts folder, so no page promises a type a shipped game lacks and
   the editor build the verifier uses is untouched. Field docs are
   copied to the properties the Weaver makes from them.
4. Two pages whose paths differ only in case fail the build on every
   host, not only on a case-insensitive disk.
5. DocFX is installed under the target folder per pin, not through
   `.config/dotnet-tools.json`, so the fast verify path never downloads
   it.

## Dependencies

- `acacia-dev-support` (pins, cargo helpers, exit),
  `acacia-ui-authoring`, `acacia-ui-api`, `acacia-ui-core`,
  `acacia-ui-style` (the UI manifest and its names), `cargo_metadata`,
  `serde-saphyr` (DocFX YAML), `serde_json`. Tests add
  `acacia-api-desc` and `acacia-ui-compiler`.
- External tools: `dotnet`, DocFX and `mdbook`.
- Dependents: none; the `docs` recipe in `.config/just/docs.just` runs
  it.

## Features

- `acacia-vfx` and `acacia-video` register those crates' UI authoring
  fragments, so their elements get pages. Both are off by default,
  since the `acacia-ui` package reaches neither; `just docs` turns both
  on.

## Testing

- `src/tests/docs/` mirrors the modules: markdown rewriting, Rust
  signatures and members from hand-built rustdoc JSON, C# members from
  DocFX YAML, UI pages from an assembled manifest, page layout and
  collisions.
- Steps: `fast.dev-tests-docs`. The crate is in `NAMED_STEP_PACKAGES`,
  so it has no breadth step.

## Entry points

- The `acacia-dev-docs` binary, run by `just docs [build|serve]`.
