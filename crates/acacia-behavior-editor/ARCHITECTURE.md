# acacia-behavior-editor

The editor side of the `acacia-behavior` package. It holds no editor
code: depending on it links `acacia-behavior` with its `inspection`
feature into the editor image, so a play session can inspect and force
behavior brains.

Package: `acacia-behavior`. Zone: tooling.

## Responsibilities

- Gives the editor's package list a `register` for the package; it adds
  nothing to the `EditorRegistry`.
- Links the behavior inspection provider into the editor, and with
  `runtime` links `acacia-editor-runtime`, the play backend that serves it.
- Holds no graph authoring: behavior graphs are edited in
  `acacia-graph-editor` behind its `behavior` feature.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `register`, empty |

## Key types

- None of its own. The inspection types it links are
  `acacia-behavior`'s `inspection` module.

## Invariants and decisions

1. The dependencies are kept for linking, not for calls, so
   `[package.metadata.cargo-machete]` lists them as ignored.
2. Inspection only reaches a brain through `InspectionTransport` in an
   active play session; a request naming another session is refused as
   `StaleSession`.

## Dependencies

- `acacia-editor-protocol`, `acacia-behavior` (`inspection`, no default
  features); `runtime` adds `acacia-editor-runtime`.
- Dependents: `acacia-editor-app` (its `editor-package-acacia-behavior`
  feature), `acacia-acceptance` (with `runtime`).

## Features

- `runtime`: links `acacia-editor-runtime`; the integration test needs it.

## Testing

- `tests/integration/main.rs` (needs `runtime`): the image links the
  behavior inspection provider, and an editor play session captures a
  brain record and forces a condition through `InspectionTransport`.
- Steps: `breadth.acacia-behavior-editor` (feature `runtime`).

## Entry points

- `register`, called from `crates/acacia-editor-app/src/package_editors.rs`
  and `crates/acacia-acceptance/src/linked_packages.rs`.
