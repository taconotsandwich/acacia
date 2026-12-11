# acacia-persistence-editor

The editor side of the persistence package: a Play setup hook that gives
a Play session the same save data the built player of the same project
keeps.

Package: `acacia-persistence`. Zone: tooling.

## Responsibilities

- Registers a `PlaySetupHook` in the editor registry, run once the
  project's authored settings are in and before the Play world loads.
- Reads the project's manifest and persistence settings and hands them to
  `PlayerPersistence` of `acacia-runtime`, which owns the save location,
  the slot limit and the protection. Holds no storage logic of its own.

## Layout

| Module | Responsibility |
|---|---|
| crate root (`src/lib.rs`) | `register`: adds the Play setup when `runtime` is on, nothing otherwise |
| `play` (`runtime` only) | The hook: `configure` and `player_persistence` |

## Key types

- None of its own. It fills `PlaySetupHook` and reads `PlaySetup` from
  `acacia-editor-runtime`, and builds `PlayerPersistence` from
  `acacia-runtime`.

## Flow

1. `player_persistence` loads `ProjectManifest` from the project root; a
   missing manifest counts as the default one.
2. It resolves the engine packages with `resolve_engine_packages`. Without
   `acacia-persistence` the hook installs nothing.
3. It reads `load_persistence_settings` and builds a `PlayerPersistence`
   from the project name, the slot limit, the encryption and integrity
   names and the secret key variable.
4. `configure` installs that persistence in the Play app, under the
   host's `data_dir` when `PlaySetup` names user paths, otherwise where the
   player keeps it.

## Invariants and decisions

1. Play and the player build their persistence from the same settings
   through the same `PlayerPersistence`, so a save written in Play is the
   one the player reads.
2. Every failure (manifest, package resolution, settings, install) becomes
   a backend `PlayError`, so Play refuses to enter rather than running
   without saves.
3. The hook lives behind `runtime` because it links `acacia-runtime`. The
   editor app carries the crate without it, so its `register` adds
   nothing; the play child turns `runtime` on.

## Dependencies

- `acacia-editor-protocol`, `acacia-app`, `acacia-editor-play`,
  `acacia-project`; with `runtime`, `acacia-editor-runtime` and
  `acacia-runtime` (its `acacia-persistence` feature). Dev-dependencies
  include `acacia-asset` (`authoring`) for test project stores.
- Dependents: `acacia-editor-app` and `acacia-play-child`, each through
  its `editor-package-acacia-persistence` feature.

## Features

- `runtime`: the Play setup hook. Turned on by `acacia-play-child`.

## Testing

- `src/tests/play/mod.rs` runs the hook against temporary projects: the
  player's save location and slot limit, the same protection as the
  player, and nothing installed without the package.
- `tests/integration/main.rs` (needs `runtime`) enters Play through
  `RuntimePlayBackend` and expects an unknown persistence field or a
  persistence setting in the wrong scope to be refused.
- Step: `breadth.acacia-persistence-editor`, run with `runtime` on.

## Entry points

- `register`, called from `crates/acacia-editor-app/src/package_editors.rs`
  and `crates/acacia-play-child/src/package_editors.rs`.
