# acacia-pkg

Project packages: the `package.toml` manifest, dependency resolution
against git tags and a registry index, `packages.lock`, the shared git
cache and the read-only per-project checkouts, plus the asset and C#
rules a package must follow at its boundary.

Package: none. Zone: tooling.

## Responsibilities

- Owns the package manifest and dependency formats, the resolver, the
  lockfile, the registry index reader, local overrides, the bare-clone
  cache and each project's checkout tree (`project_packages_dir`).
- Owns the package boundary rules: package assets merge under `pkg://`
  keys, and package C# scripts compile from the package's own project.
- Makes a new package's files (`scaffold`) for `acacia pkg new` and the
  launcher's `Acacia.Launcher.Packages.Create`.
- Holds no command-line surface and writes no project manifest: the
  `acacia pkg` commands in `acacia-cli` edit `<name>.acaprj` and
  `packages.lock` and call this crate.
- Runs every external program (`git`, `tar`) through
  `acacia-process-supervisor` under one `PackageControl`.

## Layout

| Module | Responsibility |
|---|---|
| `manifest` | `PackageManifest` (`package`, `engine`, `dependencies`, `exports`), `validate_package_name`, `PackageNameError` |
| `dependency` | `PackageDependency`: `GitTag`, `GitBranch`, `GitRev`, `Path`, `Registry`, and its strict deserializer |
| `resolver`, `resolved` | `VersionProvider`, `InMemoryProvider`, `Resolver`; the `ResolvedGraph` of `ResolvedEntry` it returns |
| `git_version_provider` | `GitVersionProvider` (versions from `v<semver>` tags) and `RegistryVersionProvider` (registry entries, git for the rest) |
| `registry` | `PackageRegistry` over a local clone of the index, `RegistryEntry`, `RegistryConfig`, `DEFAULT_REGISTRY_URL`, `check_trust_warning` |
| `lockfile` | `Lockfile` and `LockfileEntry`, format `LOCKFILE_VERSION`; `LockfileEntryError`, why an entry was refused |
| `git_cache`, `checkout` | `GitCache` (bare clones in the machine cache); `Checkout` (read-only extracted trees per project) |
| `local_overrides` | `LocalOverrides`: machine-local package paths per project |
| `control`, `error` | `PackageControl` (deadline, cancellation, process runs, file locks); `PkgError` |
| `asset_merge`, `csharp` | `merge_package_assets`, `validate_cross_boundary_refs`; `resolve_package_script_projects` and `package_assembly_name` |
| `scaffold` | `create_package`: a new package's manifest, asset and world folders, C# project named by `package_assembly_name`, `.gitignore` and git repository, and the `global.json` SDK pin its caller hands in, as `acacia-project` owns those versions. It checks the name on its own (`PkgError::InvalidPackageName`) and never writes into a folder that exists (`PkgError::DirectoryExists`) |

## Key types

- `PackageDependency`: one source per dependency. The deserializer
  accepts exactly one of `git`, `path` or `registry`, and a git source
  takes exactly one of `tag`, `branch` or `rev`.
- `Resolver`: walks the graph breadth first through a `VersionProvider`,
  then picks for each package the highest version every requirer
  accepts. A tag pins `=<version>`; a branch, rev or path accepts any.
- `ResolvedGraph`: the result; `ResolvedEntry::is_local` marks path
  dependencies and overrides, which carry no version or commit.
- `GitCache` and `Checkout`: the machine-wide bare clones and the
  project's extracted copies at the commits the lockfile names.
- `PackageControl`: the deadline and cancellation flag one resolve,
  install or publish shares across every lock and child process.

## Flow

1. The caller converts the project's `[packages]` table to
   `PackageDependency` values and builds a `Resolver` with the project's
   engine version and its `LocalOverrides`.
2. `Resolver::resolve` runs the provider's `preflight` (registry cycles),
   collects requirements, selects versions, checks each package's
   `engine.acacia` range against the engine version, and rejects cycles.
3. The caller writes the graph as a `Lockfile`, then calls
   `Checkout::checkout` per entry: `GitCache::ensure_cloned`, then
   `git archive` and `tar` into a staging directory, then a rename over
   the old tree.
4. Builds read checkouts back: `asset_merge` folds each package's
   `assets.registry` into the project registry; `csharp` finds the
   package's `dotnet/<Assembly>/` project for its `exports.scripts`.

## Invariants and decisions

1. Formats are strict. Manifest, dependency, lockfile and registry
   readers deny unknown fields; only `LOCKFILE_VERSION` and `REGISTRY_API_VERSION`
   load. `Lockfile::to_toml` sorts packages and their dependencies, so
   one graph always writes the same file.
2. Export patterns stay inside the package: no absolute path and no `..`
   component. Script exports must match only `.cs` files.
3. A checkout is all or nothing. It is built in a temporary directory
   under the packages root, marked read-only, stamped with
   `.acacia-commit`, and renamed into place; a failed rename restores the
   previous tree. A tree whose stamp matches is reused untouched.
4. Concurrent processes serialize per clone (`<clone>.lock`) and per
   checkout (a lock per package under `.locks`); waiting on a lock spends the same
   `PackageControl` budget as the work.
5. `git_in_bare` passes `safe.bareRepository=all` and clears `GIT_DIR`,
   `GIT_WORK_TREE` and `GIT_INDEX_FILE`, so host git settings and an
   inherited repository never redirect cache commands. A failed fetch
   warns and keeps the cached revisions; a failed clone publishes
   nothing. No value from a manifest, lock or the registry reaches git
   as an option: a clone URL follows `--`, `GitCache::resolve_ref` hands
   its ref to `rev-parse --verify` after `--end-of-options`, and a commit
   is a full SHA (invariant 9).
6. Overrides are machine state: `LocalOverrides` reads only
   `AcaciaPaths::package_overrides_file`, never a file in the project.
7. Only canonical `pkg://` and `builtin://` keys cross a package
   boundary; a merged package asset never replaces a project entry.
8. Cycle errors name a concrete path: Kahn's algorithm finds the
   residue, a sorted depth-first walk reports one cycle in it.
9. A package name is one plain path segment (`validate_package_name`):
   ASCII letters, digits, `-`, `_` and `.`, never starting with a dot and
   never a Windows device name such as `NUL` or `nul.txt`. It is checked
   wherever a name enters: manifests check their own and their
   dependencies' names, `Lockfile::from_toml` every entry's name and
   dependencies, every `Checkout` and `GitCache` method the name it is
   given, and `create_package` the new package's, before it builds a path
   or takes a lock. So every path built from a name stays under its root. A commit reaches `git archive` and
   `git show` as a revision, so `Lockfile::from_toml`, `Checkout::checkout`
   and `GitCache::read_file_at_commit` accept only a full SHA of 40 or 64
   hex digits (`is_full_commit_sha`).

## Dependencies

- `acacia-core` (`fnv1a64` for clone directory names), `acacia-paths`
  (cache, checkout and override locations), `acacia-process-supervisor`
  and `acacia-file-lock` (child processes and locks), `acacia-asset` and
  `acacia-binary` (asset registries and node values).
- Dependents: `acacia-cli` (`acacia pkg`), `acacia-launcher` (`scaffold`),
  `acacia-build` (`crates/acacia-build/src/build/packages.rs`,
  `crates/acacia-build/src/build/assets.rs`,
  `crates/acacia-build/src/build/managed_packages.rs`) and `acacia-editor`
  (`crates/acacia-editor/src/project/build/managed.rs`).

## Testing

- `src/tests/` mirrors the modules. The `checkout` and
  `git_version_provider` tests build bare repositories with the `git`
  binary, and the `scaffold` tests let it make a package's repository; `src/tests/git_cache/control.rs` (Unix) and
  `src/tests/checkout/control.rs` cover cancellation, lock budgets and
  failed publishes. `insta` snapshots pin the lockfile and merged catalog
  keys.
- `benches/resolver_cycles.rs` measures cycle detection (`package-resolver`
  in `benchmarks.toml`).
- Steps: `breadth.acacia-pkg`.

## Entry points

- Library only. `PackageManifest::load`, `Resolver::resolve`,
  `Checkout::checkout`, `merge_package_assets` and
  `resolve_package_script_projects` are what callers use.
