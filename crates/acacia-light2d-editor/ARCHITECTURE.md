# acacia-light2d-editor

The editor side of 2D lights: what the `acacia-lighting2d` package adds to
the World View, registered with the editor host so the host itself knows
nothing of 2D lights.

Package: `acacia-lighting2d`. Zone: tooling.

## Responsibilities

- Registers `PointLight2D`, `SpotLight2D`, `DirectionalLight2D` and
  `AmbientLight` and their descriptors with the World View's app, so the
  nodes it loads keep their lights.
- Marks each of the four with the light icon, so a light with nothing
  else to see shows and can be clicked.
- Draws the shapes of the lights as 2D guides while the lighting gizmos
  show.
- Holds no lighting logic and adds no light plugin: the World View draws
  no 2D lighting; components, descriptors and rendering are
  `acacia-light2d`'s.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `register` |
| `src/world_view.rs` | the components stage, the light icons and the `LightShapes2D` guide |

## Key types

- `LightShapes2D`: the private `WorldViewExtension` that draws the light
  guides, registered for the `acacia-lighting2d` package through a
  `WorldViewExtensionProvider`; the components go in through a
  `WorldViewAppStage`; the icons are `GizmoIconComponent`s of
  `GizmoKind::Light`.

## Invariants and decisions

1. A point light draws the circle its `radius` reaches around its global
   position, `CIRCLE_SEGMENTS` lines.
2. A spot light aims along its world rotation (`+X`, ignoring scale) and
   draws its outer cone rays and radius arc, plus inner cone rays when
   `0 < inner_angle < outer_angle` (or a full circle at `PI`).
3. A directional light has no reach, so it draws three parallel rays the
   way its `direction` travels, a fixed size on screen: 32 logical pixels
   long, 8 apart.
4. An ambient light has no shape; its icon is all it draws.
5. Guides draw one logical pixel wide in the palette's guide color, and
   in the accent for every selected light, as every World View guide
   does.
6. Guides draw only on the editor surface, in the 2D view, and only while
   the lighting gizmo group shows, the group that hides the icons too.

## Dependencies

- `acacia-light2d`, `acacia-editor-host`, `acacia-editor-protocol`,
  `acacia-editor-theme`, `acacia-app`, `acacia-core`, `acacia-ecs` and
  `acacia-node` (`dimension-2d`), and `glam`.
- Tests: `acacia-rendering-editor` (`host`), to load a world and click
  its icons; `acacia-editor-test-support` (`world-view`),
  `acacia-gizmos`, `acacia-binary` and `uuid`.
- Dependents: `acacia-editor-app` (`editor-package-acacia-lighting2d`).

## Features

- None: the crate is only the World View's.

## Testing

- `src/tests/world_view.rs`: the point light circle has the radius, the
  spot light cone rays and arc follow rotation, the directional rays run
  the way the light travels, every selected light takes the accent, hiding
  the lighting group or leaving the 2D view hides the shapes, every 2D
  light is marked with the light icon, and a World View that loads a node's
  2D light keeps its radius, cone, shadow settings and cookie and shows
  an icon a click selects until the lighting gizmos hide.
- Steps: `breadth.acacia-light2d-editor`.

## Entry points

- `register`, called from `crates/acacia-editor-app/src/package_editors.rs`.
