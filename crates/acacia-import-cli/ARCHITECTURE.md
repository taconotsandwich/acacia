# acacia-import-cli

The `acacia import` command: imports every asset of a project for one
target, or stages an external model with the local files it references
and imports it.

Package: none. Zone: tooling.

## Responsibilities

- Turns a target platform and `ImportRole` into an exact
  `ImportTarget` and runs the import through the `ProjectImportService`
  the caller's opener opens for the project and that target, once the
  command's own checks pass. The opener decides the importers the
  service hosts, the cache retry and the cancellation of its opening.
- Stages an external FBX, glTF, GLB or OBJ source and its dependencies
  under the project's assets folder, imports its textures and points
  the model's importer settings at them.
- Optionally publishes the committed import generation to the tracked
  imports baseline of the project.
- Holds no importer and no pipeline logic; `acacia-import` does the
  work and the format crates only report a model's dependencies. The
  crate forbids `unsafe`.

## Layout

| Module | Responsibility |
|---|---|
| `import` | `cmd_import_report`: import everything under the assets folder for one target, print retried cache entries, Stage 2 compile diagnostics and a summary to stderr, and return the `ImportReport`; `cmd_import_paths`: import the named project-relative assets, forced or not, and return the asset of each, ending once the caller sets its cancellation flag. Each opens its service through the caller's opener only once the project has an assets folder and every named path lies under it |
| `import_model` | `cmd_import_source`, `stage_external_model`, `cmd_import_model_with_service` (`import-worker-fixtures`); `ImportModelReport`, `StagedModel`, `StagedDependency`, `StagedDependencyKind`; path safety and the texture settings table |
| `import_model::format` | `ModelFormat` from the file extension and its `dependencies`, through each format crate's model dependency function |
| `error` | `ImportCliError`, wrapping manifest, import, registry, loader, I/O, and model staging errors |

## Key types

- `ImportModelReport`: source and staged paths, the model's asset id,
  the staged dependencies, the imported texture ids and the duration;
  it serializes for the command's JSON output.
- `StagedDependency`: one referenced file with its authored reference,
  source-relative path, source and staged paths and its
  `StagedDependencyKind` (`Texture` or `Auxiliary`).
- `ImportCliError`: keeps the structured `ImportFailure` from
  `acacia-import` intact when it converts.

## Flow

`cmd_import_source` resolves the target, then `stage_external_model`
checks the extension, canonicalizes the source and asks the format for
its dependencies. Staging copies the source and every dependency into a
folder named after the sanitized file stem under the imported folder of
the project's assets, and only then does the caller's opener open the
service. The import checks that every texture is bound to
the `image` importer, opens one transaction, force-imports the textures,
writes their asset keys into the model's `textures` setting,
force-imports the model and commits.

## Invariants and decisions

1. Only .fbx, .gltf, .glb and .obj sources are accepted; a format whose
   feature is not compiled fails, naming the engine package it needs.
2. Dependency references must be relative, stay inside the source
   folder, contain no backslash outside Windows and not be empty; a
   `file:` prefix is stripped first. A reference that resolves two ways is
   rejected.
3. The canonical location of each dependency must match its authored
   relative path, and no two staged files may collide when compared
   case-insensitively with forward slashes.
4. No staging path may pass through a symlink, and a staged file is
   copied only when it is not already the source.
5. Textures and model import in one transaction with forced reimport,
   so a model never commits pointing at textures that failed.
6. Model settings keep every other registry setting from an earlier
   import and replace only the `textures` table.
7. The opener gets the exact target, whose role says the runtime its
   host plugins build for: the client runtime for editor and client
   imports, the server runtime for server imports.

## Dependencies

- `acacia-import` (no default features) for the project import
  service; `acacia-asset` (`authoring`) for targets, keys and settings;
  `acacia-binary` for setting values; `acacia-core`, `acacia-project`
  and `acacia-loader` for ids and error types; `serde`, `thiserror`,
  `tracing`.
- `acacia-fbx`, `acacia-gltf` and `acacia-obj` (each with `mesh`) and
  `acacia-model-import`, behind the format features.
- Dependents: `acacia-cli` (its `import` feature).

## Features

- Engine package features (the `default` list) forward to the same
  features of `acacia-import` (`acacia-rendering` also enables
  `acacia-import/shader-compiler`); `just packages sync --write` writes
  them from the package catalog.
- `acacia-import-gltf`, `acacia-import-fbx`, `acacia-import-obj`: also
  add the format crate, so staging can find that format's dependencies.
- `import-worker-fixtures`: forwards to `acacia-import` and exports
  `cmd_import_model_with_service`, which imports through a service the
  caller built after checking its project root and target.

## Testing

- `src/tests/` covers role to target mapping, a whole project import,
  staging with dependencies, rejection of missing, unsafe, colliding
  and out-of-folder dependencies, unsupported extensions, the model
  settings table, a service for another project, publishing to the
  import store, and the project and target the opener gets, which no
  import whose checks fail calls. `import_external_fbx_from_env_path`
  is ignored and runs only on a file named by `ACACIA_TEST_FBX`.
- `tests/integration/` imports FBX, OBJ, glTF and GLB fixtures with
  their textures, keeps registry settings on rerun, and rejects path
  escapes through parents, absolute paths and symlinks.
- Steps: `fast.import-format-contracts`, `fast.import-cli-worker-imports`,
  `isolation.import-cli-default-check`,
  `isolation.import-cli-default-negative-test` (runs
  `stage_external_model_rejects_unsupported_extension` by exact name).

## Entry points

- `cmd_import_report`, `cmd_import_paths` and `cmd_import_source`, called by
  the import route in `crates/acacia-cli/src/import.rs` with
  `acacia_build::build::open_import_service` as the opener.
- `stage_external_model` and `cmd_import_model_with_service`, used by
  `tests/integration/main.rs`.
