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
`just bundle build [<selector>]` take one selector (defaulting to `full`
when omitted):

| Selector | Resolves to |
|---|---|
| `core` | `acacia-core` alone (`cli,managed-engine`) |
| `editor-core` | `acacia-editor` closure (`acacia-core,acacia-editor,acacia-input,acacia-rendering,acacia-ui,acacia-window`; adds `managed-editor,editor-app,launcher`) |
| `2d`, `3d` | dimension-focused editor bundles |
| `headless` | `*` excluding `acacia-editor` (`cli,managed-engine`) |
| `full` | `acacia-editor` plus every optional package (full headed bundle) |
| `<path>.toml` | custom editor build profile TOML |
| `<pkg>` or `<pkg1>,<pkg2>` | canonical `acacia-*` ids resolved to `acacia-core` plus their transitive `requires` closure |

Bundled profile files sit under
`crates/acacia-engine-packages/profiles/editor/<id>.toml`.

Every build you run of something a profile scopes goes through the
narrowest profile or package list that covers your change (`core`,
`editor-core`, `2d`, `3d`, or explicit `acacia-*` ids): the composition
roots, `acacia-acceptance`, the managed assemblies and the bundles. Their
`default` features turn on every package, so a build without the profile
is a `full` build. Never default to `full` or loop over every bundled
profile outside final integration or bundle verification.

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
  `play_child_cargo_features` (`acacia-play-child`, combined with
  `play-backend`), `cli_cargo_features` (`acacia-cli`, combined with
  `build,run,test,import`, plus `lighting` if `acacia-rendering3d` is
  enabled and `editor` if `acacia-editor` is enabled),
  `import_cargo_features` (`acacia-import --bin acacia-import-worker`,
  combined with `import-worker`), `runtime_cargo_features`
  (`acacia-runtime`), and `acceptance_cargo_features` (`acacia-acceptance`,
  combined with the base features the target needs).

Use `--format shell` to drive fast bare-metal checks on one profile:

```bash
eval "$(just packages plan --engine-profile <selector> --format shell)"

# Linux runtime with windowing enabled (acacia-window in $enabled):
# `--no-default-features` strips default display backends, so add linux-x11,linux-wayland.
cargo check --locked -p acacia-runtime --no-default-features --features "$runtime_cargo_features,linux-x11,linux-wayland"

# When acacia-editor is in $enabled:
cargo check --locked -p acacia-editor-app --no-default-features --features "$cargo_features"

# Managed C#: pass via env var (or escape `;` as `%3B` in -p:AcaciaEnginePackageDefines=...).
AcaciaEnginePackageDefines="$managed_defines" dotnet build dotnet/Acacia/Engine/Acacia.Engine.csproj -nologo
AcaciaEditor=true AcaciaEnginePackageDefines="$managed_defines" dotnet build dotnet/Acacia/Editor/Acacia.Editor.csproj -nologo
```

Each crate with a feature list above builds with `--no-default-features`
and that list, for `check`, `clippy`, `test`, `bench` and `run` alike.
`acacia-acceptance`'s package features are the package ids, and `harness`
and `facade` are the rest of its `default`. Lint its library and binaries
at the profile, and each bench the change touches with that bench's
`required-features` added:

```bash
cargo clippy -p acacia-acceptance --lib --bins --locked --no-default-features \
  --features "harness,facade,$acceptance_cargo_features" -- -D warnings
cargo clippy -p acacia-acceptance --bench <bench> --locked --no-default-features \
  --features "<required-features>,$acceptance_cargo_features" -- -D warnings
```

Its integration test binary builds only with every package: some of its
modules use packages their `cfg` gates don't name, and shared fixtures go
unused at narrower profiles, so `--all-targets` and `--test integration`
fail there. Run the integration tests through the `just check` steps that
cover them.

`just check` and `just plan` take `--engine-profile <selector>` (defaulting
to the minimum profile derived from the change, or `full` with no change;
see `.agents/skills/acacia-check/SKILL.md`). `just prove mutants` and
`just coverage` take the same option and default and pass it to every plan
and check they run (see the acacia-prove and acacia-coverage skills).
`just bench build` and `just bench run` accept `--engine-profile <selector>`
(defaulting to each target's own required packages when omitted).

Notice why `AcaciaEnginePackageDefines` is set in the environment: MSBuild
splits unescaped `;` on `-p:Name=a;b`, so `-p:` without `%3B` escaping
drops every package define after the first.

A build with package defines writes to `target/dotnet/filtered/bin`, not
`target/dotnet/bin`: the repository's `Directory.Build.props` keeps the
whole engine's outputs, which tests read without building, apart from
every selection's.

## 3. Staged development bundles (`just bundle`)

```bash
just bundle build [<selector>] [--release] [--clean] [--target-platform fedora|steamos|ubuntu|macos] [--package]
just bundle dev install [<selector>] [--prefix <abs>] [--release] [--clean]
just bundle dev use <id> [--prefix <abs>]
just bundle dev list [--prefix <abs>]
just bundle dev uninstall <id> [--prefix <abs>]
```

`just bundle build` builds only the artifacts in `bundle_artifacts` and
stages `target/dev-app.noindex/acacia.app` on headed macOS or
`target/dev-bundle/acacia-<platform>` elsewhere. `dev list` marks slots
whose selector this checkout no longer resolves as `outdated`.

## 4. Contracts and generated sync

| Command | Checks or generates |
|---|---|
| `just packages [--json]` | Compile/ownership contracts across workspace `Cargo.toml`s (15 feature contexts), all 6 bundled profiles, `crate-ownership-closure`, `engine-dependency-model`, `managed-server-headlessness` and `edge-feature-purity` |
| `just packages sync [--write] [--json]` | Verifies (or with `--write`, regenerates) package Cargo features, editor links and `dotnet/Acacia/{Engine,Editor}/Acacia.{Engine,Editor}.PackageSources.props` from `catalog/{packages,managed-sources}.toml` |
| `just packages managed` | Runs `Acacia.PackageContract` to check C# references across every dependency-valid package selection; accepts no profile filter |
| `just check fast --only fast.engine-package-sync` | Runs `just packages` plus `acacia-dev-catalog package-steps` so verifier steps stay scoped to tested packages |

Never hand-edit generated feature lists in composition-root `Cargo.toml`s
or `Acacia.{Engine,Editor}.PackageSources.props`; edit `packages.toml` or
`managed-sources.toml` and run `just packages sync --write`.
