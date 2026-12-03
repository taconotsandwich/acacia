# acacia-physics2d-editor

The editor side of the `acacia-physics2d` package: it adds the 2D physics
plugin to the World View's app.

Package: `acacia-physics2d`. Zone: tooling.

## Responsibilities

- Registers one `WorldViewAppStage` that adds `PhysicsPlugin2D` to the
  World View app, so edited scenes simulate 2D physics.
- Holds no physics code of its own.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `register`, the package editor's entry into an `EditorRegistry` |
| `world_view` | The stage: package `acacia-physics2d`, order 40, applies `PhysicsPlugin2D` |

## Key types

None.

## Invariants and decisions

1. Without `world-view`, `register` adds nothing, so the crate builds
   without `acacia-editor-host` or a physics backend.
2. World View stages run sorted by order, then package, so the physics
   plugin is added at a fixed point among the other packages' stages.

## Dependencies

- `acacia-editor-protocol` always; `acacia-app`, `acacia-editor-host` and
  `acacia-physics2d-rapier` with `world-view`.
- Dependents: `acacia-editor-app`, through its
  `editor-package-acacia-physics2d` feature.

## Features

- `world-view`: compiles the World View stage and its dependencies.
  Turned on by `editor-package-acacia-physics2d` in `acacia-editor-app`.

## Testing

- The crate has no tests. `breadth.acacia-physics2d-editor` is listed in
  `ROWS_WITHOUT_TESTS`.

## Entry points

- `register`, called from `crates/acacia-editor-app/src/package_editors.rs`.
