# acacia-navigation2d-editor

The editor side of the `acacia-navigation2d` package: it adds the 2D
navigation plugin to the World View's app.

Package: `acacia-navigation2d`. Zone: tooling.

## Responsibilities

- Registers one `WorldViewAppStage` that adds `NavigationPlugin2D` to the
  World View app, so edited scenes bake and run 2D navigation and fill
  the navigation debug buffer.
- Holds no navigation code of its own. The debug overlay that draws the
  buffer lives in `acacia-navigation-core-editor`.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `register`, the package editor's entry into an `EditorRegistry` |
| `world_view` | The stage: package `acacia-navigation2d`, order 50, applies `NavigationPlugin2D` |

## Key types

None.

## Invariants and decisions

1. Without `world-view`, `register` adds nothing, so the crate builds
   without `acacia-editor-host` or `acacia-navigation2d`.
2. World View stages run sorted by order, then package. Order 50 puts the
   2D plugin before the 3D navigation stage (51) and the navigation
   overlay (52).

## Dependencies

- `acacia-editor-protocol` always; `acacia-app`, `acacia-editor-host` and
  `acacia-navigation2d` with `authoring` under `world-view`.
- Dependents: `acacia-editor-app` and `acacia-acceptance`, through their
  navigation 2D package features.

## Features

- `world-view`: compiles the World View stage and its dependencies.
  Turned on by `editor-package-acacia-navigation2d` in `acacia-editor-app`.

## Testing

- The crate has no tests. `breadth.acacia-navigation2d-editor` is listed
  in `ROWS_WITHOUT_TESTS`.

## Entry points

- `register`, called from `crates/acacia-editor-app/src/package_editors.rs`
  and `crates/acacia-acceptance/src/linked_packages.rs`.
