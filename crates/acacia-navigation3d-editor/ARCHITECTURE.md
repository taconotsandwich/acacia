# acacia-navigation3d-editor

The editor side of the `acacia-navigation3d` package: it adds the 3D
navigation plugin to the World View's app and turns the navigation debug
drawing on and off with the editor's navigation overlay.

Package: `acacia-navigation3d`. Zone: tooling.

## Responsibilities

- Registers one `WorldViewAppStage` that adds `NavigationPlugin3D` to the
  World View app, so edited scenes run 3D navigation and fill the
  navigation debug buffer.
- Registers one `WorldViewExtensionProvider` whose extension keeps
  `NavDebugConfig` enabled only while the overlay is visible on the
  editor surface in the 3D view mode.
- Holds no navigation code of its own.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `register`, the package editor's entry into an `EditorRegistry` |
| `world_view` | The stage (package `acacia-navigation3d`, order 51, applies `NavigationPlugin3D`) and the overlay extension (order 20) |

## Key types

None.

## Invariants and decisions

1. Without `world-view`, `register` adds nothing, so the crate builds
   without `acacia-editor-host` or `acacia-navigation3d`.
2. World View stages run sorted by order, then package. Order 51 puts
   the 3D plugin after the 2D navigation stage (50) and before the
   navigation overlay (52).
3. The extension syncs `NavDebugConfig` before each World View update and
   whenever the navigation overlay changes. The runtime surface and the
   2D view mode keep it off while the overlay stays visible.

## Dependencies

- `acacia-editor-protocol` always; `acacia-app`, `acacia-ecs`,
  `acacia-editor-host`, and `acacia-navigation` and `acacia-navigation3d`
  with `authoring` under `world-view`.
- Dependents: `acacia-editor-app` and `acacia-acceptance`, through their
  navigation 3D package features.

## Features

- `world-view`: compiles the stage, the extension and their
  dependencies. Turned on by `editor-package-acacia-navigation3d` in
  `acacia-editor-app` and by `world-view-navigation3d-tests` in
  `acacia-acceptance`.

## Testing

- `src/tests/world_view.rs` drives a `ContributionView` and checks the
  overlay defaults off, follows visibility, and stays off outside the
  editor 3D surface.
- Steps: `breadth.acacia-navigation3d-editor` with `world-view`, listed
  in `ROWS_WITHOUT_TESTS`, so the zero-test guard does not judge it;
  `gpu.host-viewport-model` runs the acceptance World View navigation 3D
  tests.

## Entry points

- `register`, called from `crates/acacia-editor-app/src/package_editors.rs`
  and `crates/acacia-acceptance/src/linked_packages.rs`.
