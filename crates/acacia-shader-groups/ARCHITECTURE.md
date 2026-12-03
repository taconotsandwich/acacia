# acacia-shader-groups

The types each package's `-shader-aot` crate declares its shaders with
for player bakes: which variant sets exist and which engine packages a
bake must enable to include them.

Package: `acacia-rendering`. Zone: tooling.

## Responsibilities

- Defines `ShaderGroup`, `ShaderRegistry` and `CrateRegistry`. Holds no
  shaders and compiles nothing.
- A build tool: it must stay out of the shipped runtime graph (see
  Invariants).

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | The three types and `ShaderGroup::selected_by` |

## Key types

- `CrateRegistry`: a crate name and its `ShaderVariantSet`s, the unit
  `acacia-shader-aot` validates and bakes.
- `ShaderGroup`: a named slice of variant sets plus `requires`, a list
  of clauses; every clause needs one of its packages enabled.
  `selected_by` evaluates that against the enabled package list.
- `ShaderRegistry`: what a bake collects. Each package's `-shader-aot`
  crate has a `register` function that pushes its `CrateRegistry` and
  its `SHADER_GROUPS` here.

## Invariants and decisions

1. Selection is an AND of ORs over exact package ids: no clauses means
   always selected, an empty clause means never.
2. The crate never enters the shipped runtime graph.
   `absent_from_shipped_runtime_graph` in `acacia-shader-aot` checks
   that it is unreachable from `acacia-runtime` and
   `acacia-engine-packages` over normal edges.
3. In the build, editor-shaders and acceptance feature contexts, a
   package that lists this crate gets `dep:acacia-shader-groups` in its
   feature entries (`shader_provider_feature_entries` in
   `acacia-engine-packages`).

## Dependencies

- `acacia-shader` with `authoring`, for `ShaderVariantSet`.
- Dependents: `acacia-shader-aot`, every package's `-shader-aot` crate,
  `acacia-shader-test-support`, `acacia-build`, `acacia-editor-shaders`
  and `acacia-acceptance`.

## Testing

- `src/tests/mod.rs`: clause semantics, exact matching of owned strings,
  the empty-clause and no-clause cases.
- Step: `breadth.acacia-shader-groups`.

## Entry points

None.
