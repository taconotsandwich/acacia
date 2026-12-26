---
name: acacia-packages
description: Resolves engine package profiles and builds scoped composition roots, managed assemblies and development bundles with `just packages` and `just bundle` - the `packages.toml` and `managed-sources.toml` catalogs, bundled profiles and package selectors, `just packages plan`, narrow Rust and C# inner-loop builds, `just packages`, `just packages sync`, `just packages managed`, and `just bundle build` and `dev`. Use when building or checking a scoped engine profile or package selection, running `just packages` or `just bundle`, or editing `packages.toml`, `managed-sources.toml` or editor profiles.
---

# Package profiles and scoped builds

Engine features live in optional packages declared in
`crates/acacia-engine-packages/catalog/packages.toml` and mapped into
managed C# sources by `crates/acacia-engine-packages/catalog/managed-sources.toml`.
`just packages` plans, syncs and checks those contracts; `just bundle`
builds and stages runnable development bundles from the same selector.

## 1. Selectors: profiles and package closures

Both `just packages plan --engine-profile <selector>` and
`just bundle build [<selector>]` take one selector (defaulting to `core`
when omitted, like every entry point that takes one):

| Selector | Resolves to |
|---|---|
| `core` | `acacia-core` alone (`cli,managed-engine`) |
| `editor-core` | `acacia-editor` closure (`acacia-core,acacia-editor,acacia-input,acacia-rendering,acacia-script-rs,acacia-ui,acacia-window`; adds `managed-editor,editor-app,launcher`) |
| `2d`, `3d` | dimension-focused editor bundles |
| `headless` | `*` excluding `acacia-editor` (`cli,managed-engine`) |
| `full` | `acacia-editor` plus every optional package (full headed bundle); the release install's and CI tier runs' profile, never a development one |
| `<path>.toml` | custom editor build profile TOML |
| `<pkg>` or `<pkg1>,<pkg2>` | canonical `acacia-*` ids resolved to `acacia-core` plus their transitive `requires` closure |

Bundled profile files sit under
`crates/acacia-engine-packages/profiles/editor/<id>.toml`.

Every build you run of something a profile scopes goes through `core`
or the comma list of the engine packages your change is in: the
composition roots, the managed assemblies and the bundles. Their
`default` features turn on every package, so a bare cargo build of one
without the profile's feature list is a `full` build. `full` belongs only
to the release install and the CI recipes that name it; never build at
it, at a derived profile or at every bundled profile for development.

## 2. `just packages plan` and narrow inner-loop builds

```bash
just packages plan [--engine-profile <selector>] [--format json|shell] [--manifest-out <path>]
```

`--format shell` prints shell-quoted variables for the resolved closure:

- **Closure & artifacts:** `source` (`profile` or `custom`), `mode`,
  `profile_name`, `bundle_artifacts`, `manifest_path`, `requested`,
  `enabled`.
- **Managed defines:** `managed_defines`
  (`ACACIA_ENGINE_PACKAGE_FILTERED;ACACIA_ENGINE_PACKAGE_<PKG>;...`).
- **Crate feature lists:** `cargo_features` (`acacia-editor-app`),
  `editor_cli_cargo_features` (`acacia-editor-cli`),
  `play_child_cargo_features` (`acacia-play-child`, with default features
  off: combined with
  `play-backend,gamepad,input-maps,node-references,presentation` for
  the prebuilt child; generated Play images combine `dimension-2d,dimension-3d`
  and the project's `[build.features]` switch features (`gamepad`,
  `input-maps`, `node-references`) selected through `play_cargo_features()`
  with `play-backend` for Play, `project-tests` for discovery and
  `TestHost::App` Play-test images under `play/tests`, or
  `editor-project-tests` for `TestHost::Editor` authoring-test images under
  `play/editor-tests`), `cli_cargo_features` (`acacia-cli`, combined with
  `build,run,test,import`, plus `lighting` if `acacia-rendering3d` is
  enabled and `editor` if `acacia-editor` is enabled),
  `import_cargo_features` (`acacia-import --bin acacia-import-worker`,
  combined with `import-worker`), and `runtime_cargo_features`
  (`acacia-runtime`).

Use `--format shell` to drive fast bare-metal checks on one profile.
On a machine without system `mold` (which `.cargo/config.toml` selects on
Linux x86_64) or other pinned `local/` tools on `PATH`, load the local
environment first (`. ./.config/just/local-env && acacia_local_env "$PWD"`):

```bash
. ./.config/just/local-env && acacia_local_env "$PWD"
eval "$(just packages plan --engine-profile <selector> --format shell)"

# Linux runtime with windowing enabled (acacia-window in $enabled):
# `--no-default-features` strips default display backends, so add linux-x11,linux-wayland.
cargo check --locked -p acacia-runtime --no-default-features --features "$runtime_cargo_features,linux-x11,linux-wayland"

# When acacia-editor is in $enabled:
cargo check --locked -p acacia-editor-app --no-default-features --features "$cargo_features"

# Managed C#: pass via env var (or escape `;` as `%3B` in -p:AcaciaEnginePackageDefines=...),
# with an absolute output folder for each selector.
export AcaciaEnginePackageDefines="$managed_defines"
export AcaciaDotnetOutputRoot="$PWD/target/dotnet/manual/<selector>"
dotnet build dotnet/Acacia/Engine/Acacia.Engine.csproj -nologo
AcaciaEditor=true dotnet build dotnet/Acacia/Editor/Acacia.Editor.csproj -nologo
```

Each crate with a feature list above builds with `--no-default-features`
and that list, for `check`, `clippy`, `test`, `bench` and `run` alike.

`just check`, `just plan` and `just lint` take `--engine-profile <selector>`
(defaulting to `core`; see `.agents/skills/acacia-check/SKILL.md`).
`just prove` (mutants, Kani and Miri) and `just coverage` take the same
option and default and pass it to every plan and check they run (see the
acacia-prove and acacia-coverage skills). `just bench build` and
`just bench run` accept `--engine-profile <selector>` with the same
default, and refuse a target whose required packages the profile lacks.

Notice why `AcaciaEnginePackageDefines` is set in the environment: MSBuild
splits unescaped `;` on `-p:Name=a;b`, so `-p:` without `%3B` escaping
drops every package define after the first.

A build with package defines needs a folder of its own in
`AcaciaDotnetOutputRoot`; `Directory.Build.props` refuses an
`Acacia.Engine` build without one. Only the whole engine's plain editor
build writes to `target/dotnet`, where tests read it without building.
`just check` picks the folder of each profile itself, under
`target/dotnet/filtered/`.

## 3. Staged development bundles (`just bundle`)

```bash
just bundle build [<selector>] [--release] [--clean] [--target-platform fedora|steamos|ubuntu|macos] [--package]
just bundle dev install <id> [<selector>] [--prefix <abs>] [--release] [--clean] [--target-platform fedora|steamos|ubuntu|macos]
just bundle dev use <id> [--prefix <abs>]
just bundle dev list [--prefix <abs>]
just bundle dev uninstall <id> [--prefix <abs>]
```

`just bundle build` builds only the artifacts in `bundle_artifacts` and
stages `target/dev-app.noindex/acacia.app` on headed macOS or
`target/dev-bundle/acacia-<platform>` elsewhere. `dev install` builds the
selector, `core` when omitted, into the slot `<id>`. `dev list` marks slots
whose selector this checkout no longer resolves as `outdated`.

## 4. Contracts and generated sync

| Command | Checks or generates |
|---|---|
| `just packages [--json]` | Compile and ownership contracts across every feature context of the workspace `Cargo.toml`s, every bundled profile, crate ownership, the engine dependency model, managed sources and defines, and the generated files; prints one line per contract |
| `just packages sync [--write] [--json]` | Verifies (or with `--write`, regenerates) package Cargo features, native links and shader lists, and `dotnet/Acacia/{Engine,Editor}/Acacia.{Engine,Editor}.PackageSources.props`, and the `.PackageSources.props` beside each C# test project, from `catalog/{packages,managed-sources}.toml` |
| `just packages managed` | Runs `Acacia.PackageContract` to check C# references across every dependency-valid package selection; accepts no profile filter |
| `just check fast --only fast.engine-package-sync` | Runs `just packages` plus `acacia-dev-catalog package-steps` so verifier steps stay scoped to tested packages |

Never hand-edit generated feature lists in composition-root `Cargo.toml`s
or `Acacia.{Engine,Editor}.PackageSources.props`, and the
`.PackageSources.props` beside each C# test project; edit `packages.toml`
or `managed-sources.toml` and run `just packages sync --write`.
