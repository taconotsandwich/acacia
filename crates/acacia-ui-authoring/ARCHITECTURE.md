# acacia-ui-authoring

The process-wide registry through which optional engine packages add
their UI authoring fragments, and where tooling asks for the manifest a
UI document compiles against.

Package: `acacia-ui`. Zone: tooling.

## Responsibilities

- Collects package `UiAuthoringFragment`s without naming or linking any
  package crate, and hands them to `assemble_authoring_manifest` in
  `acacia-ui-compiler`, which adds the engine's own fragments.
- Holds no merge rules and no entries of its own: validation is
  `merge_authoring_fragments` in `acacia-ui-api`.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `UIAuthoringContributor`, `UIAuthoringRegistry`, the global registry and its free functions |

## Key types

- `UIAuthoringContributor`: anything that yields a fragment; every
  `Fn() -> UiAuthoringFragment` is one.
- `UIAuthoringRegistry`: a set of contributors. `fragments` sorts them
  by owner, then schema version, and drops adjacent identical copies;
  `manifest` merges them with the engine's own surface.

## Invariants and decisions

1. Fragment order does not depend on registration order, so the
   manifest and its digest are the same whichever composition root ran
   first.
2. Registering one fragment twice is harmless: `fragments` drops the
   copy the merge would reject as a duplicate key. One owner with two
   schema versions still fails the merge.
3. A poisoned global lock drops a registration and reads as no
   fragments; it never panics.

## Dependencies

- `acacia-ui-api` (fragment and manifest types), `acacia-ui-compiler`
  (`assemble_authoring_manifest`).
- Dependents: `acacia-ui-import` and `acacia-ui-editor` read the
  fragments or the manifest; `acacia-rendering-import`,
  `acacia-video-import` and `acacia-video-editor` register;
  `acacia-dev-docs` does both.

## Testing

- `src/tests/lib/mod.rs`: ordering, deduplication, closure and
  function contributors and conflict rejection on a local
  `UIAuthoringRegistry`. One test alone registers with the global
  registry, so no other test sees its selection change; it checks that
  both registrations reach the selection and that the manifest holds
  them and the engine's own surface.
- Step: `breadth.acacia-ui-authoring`.

## Entry points

- `register_ui_authoring_fragment` and
  `register_ui_authoring_contributor`, called from package register
  functions (`register_ui_authoring` in `acacia-rendering-import`,
  `register` in `acacia-video-import` and `acacia-video-editor`).
- `selected_ui_authoring_fragments` and `ui_authoring_manifest`.
