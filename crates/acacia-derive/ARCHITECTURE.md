# acacia-derive

The engine's procedural macros: `Component`, `NodeComponent` and
`ZoneOverride` derives and the `native_export` attribute.

Package: `acacia-core`. Zone: runtime.

## Responsibilities

- `#[derive(Component)]` implements `Component` of `acacia-ecs`;
  `#[component(enableable)]` also sets `ENABLEABLE` and implements
  `EnableableComponent`. `#[component(clone = ...)]` picks the
  `ComponentClone` constructor of `CLONE`, copy by default; fields marked
  `#[entities]` get a `MapEntities` impl and a mapping copy.
- `#[derive(NodeComponent)]` implements `NodeComponent` of `acacia-node`
  (descriptor, codec, default and `node_component_registration`).
- `#[derive(ZoneOverride)]` implements `ZoneOverride` of `acacia-zone`
  and registers its schema in `NATIVE_ZONE_SCHEMAS` off wasm. Scripts
  reach it as `acacia_zone::script::ZoneOverride`.
- `#[native_export]` adds an MSVC `/EXPORT` linker directive to an
  `acacia_` function, so an executable exports it.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | The macro entry points |
| `component` | The `Component` derive: declarations, entity marks, the `Entity` check |
| `node_component` | `attrs` (container and field options, parsed with `darling`), `naming` (display names), `codegen` |
| `zone_override`, `native_export` | The `ZoneOverride` and `native_export` expansions |
| `paths` | The `acacia-zone` root a `ZoneOverride` expansion names |

## Key types

None.

## Invariants and decisions

1. Generated code names absolute paths and reaches helpers through each
   crate's hidden `__derive` or `__private` module, so the macros need
   no runtime crate. `ZoneOverride` names `<facade>::__private::zone`
   in a crate whose manifest depends on the `acacia` facade (a game),
   under the name it gives it, `::acacia_zone::__private` in any other,
   as `acacia_macro_paths::private_root` decides.
2. `NodeComponent` requires a `key`, the UUIDv5 seed of the descriptor
   id and every field id, and a `category`.
3. `ZoneOverride` requires a struct with named fields, a `type_name` and
   a `resolve_mode` of `Ordered` or `Normalized`.
4. No `unsafe` code in the macros (`forbid(unsafe_code)`).
5. A copied component with an unmarked field whose type names `Entity`
   does not compile. The check is lexical, so a field of a nested type
   that holds entities is marked by hand.

## Dependencies

- `acacia-macro-paths` for the `ZoneOverride` root. External: `darling`,
  `syn`, `quote`, `proc-macro2`.
- `dependency_contract` (`ui_api_depends_only_on_shared_descriptors`)
  limits `acacia-ui-api`'s first-party closure, which reaches this crate
  through `acacia-ecs`, to a set that includes it.
- Re-exported by `acacia-ecs`, `acacia-node`, `acacia-ffi-abi` and the
  `script` module of `acacia-zone`; several domain crates depend on it
  directly.

## Testing

- `src/tests/`: `component` expansion and errors, `native_export`
  expansion, `node_component` parsing and the `paths` root;
  `tests/integration/main.rs`: `Component` derives against a stand-in
  `acacia_ecs`.
- `breadth.acacia-derive`.

## Entry points

- `Component`, `NodeComponent`, `ZoneOverride`, `native_export`.
