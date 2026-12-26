# acacia-navigation3d-editor

The editor side of the `acacia-navigation3d` package: it adds the 3D
navigation plugin to the World View's app, keeps the navigation debug
overlay state in step with the view, and supplies the 3D navmesh baker
that the play child runs.

Package: `acacia-navigation3d`. Zone: tooling.

## Responsibilities

- Bakes triangle geometry from `Session.Navigation.Bake` requests into a
  3D navmesh in the play child through `NavMeshBuilder3D` from
  `acacia-navigation3d`.
- Registers one `WorldViewAppStage` that adds `NavigationPlugin3D` to the
  World View app, so edited scenes run 3D navigation and fill the
  navigation debug buffer.
- Registers one `WorldViewExtensionProvider` whose extension keeps
  `NavDebugConfig` enabled only while the overlay is visible on the
  editor surface in the 3D view mode.
- Holds no navigation code of its own; every part is behind a feature, so
  each host links only what it serves.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `register`, the package editor's entry into an `EditorRegistry` |
| `bake` | The `NavMeshBaker` the play child runs: validates the geometry, maps `NavBakeParams` onto `AgentType` and `NavMeshBakeSettings3D`, returns a `NavBakeReport` |
| `world_view` | The stage (package `acacia-navigation3d`, order 51, applies `NavigationPlugin3D`) and the overlay extension (order 20) |

## Key types

None.

## Invariants and decisions

1. Without `runtime` or `world-view`, `register` adds nothing, so the
   crate builds without `acacia-editor-host`, `acacia-editor-runtime` or
   `acacia-navigation3d`.
2. The baker refuses malformed geometry (empty input, lengths not
   multiples of 3, an index past the last vertex) with its reason before
   building anything.
3. World View stages run sorted by order, then package. Order 51 puts
   the 3D plugin after the 2D navigation stage (50) and before the
   navigation overlay (52).
4. The extension syncs `NavDebugConfig` before each World View update and
   whenever the navigation overlay changes. The runtime surface and the
   2D view mode keep it off while the overlay stays visible.

## Dependencies

- `acacia-editor-protocol` always; `acacia-editor-play`,
  `acacia-editor-runtime` (`presentation`), `glam` (`runtime`);
  `acacia-app`, `acacia-ecs`, `acacia-editor-host` (`world-view`);
  `acacia-navigation` and `acacia-navigation3d` with `authoring`
  (`runtime`, `world-view`).
- Dependents: `acacia-editor-app`, `acacia-play-child`,
  `acacia-editor-integration`, `acacia-world-view-integration`.

## Features

- `runtime`: the play-child baker; turned on by
  `editor-package-acacia-navigation3d` in `acacia-play-child`.
- `world-view`: compiles the stage, the extension and their
  dependencies; turned on by `editor-package-acacia-navigation3d` in
  `acacia-editor-app`.

## Testing

- `src/tests/bake/mod.rs` tests valid quad baking and malformed geometry
  rejection.
- `src/tests/world_view.rs` drives a `ContributionView` and checks the
  overlay defaults off, follows visibility, and stays off outside the
  editor 3D surface.
- Steps: `breadth.acacia-navigation3d-editor` with `runtime` and
  `world-view`, which the zero-test guard judges; `gpu.world-view` runs
  `acacia-world-view-integration`'s navigation overlay tests.

## Entry points

- `register`, called from the package editor lists of
  `acacia-editor-app` and `acacia-play-child`.
