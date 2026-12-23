# acacia-api-desc

The descriptor data model shared by runtime components, generated C#
script descriptors, node-file serialization, editor inspectors and
binding generation: component and field descriptors and their derived
UUIDv5 ids.

Package: `acacia-core`. Zone: runtime.

## Responsibilities

- Owns `ComponentDescriptor`, `FieldDescriptor`, `FieldType` and the
  ids derived from canonical keys (`DescriptorKey`,
  `DescriptorId`, `FieldId`, `DescriptorRef`).
- Owns the canonical type-name grammar (`is_canonical_type_name`), the
  default component key table (`DEFAULT_COMPONENT_DESCRIPTOR_KEYS`) and
  the named editor icons (`EditorIcons`).
- Holds only the data model: the shipped runtime links it to resolve
  descriptor and field ids while decoding node files. Manifest assembly
  and whole-set validation live in `acacia-api-manifest`.
- Depends on no first-party crate (`dependency_contract`:
  `api_desc_has_no_first_party_dependencies`).

## Layout

| Module | Responsibility |
|---|---|
| `identity` | `DescriptorKey` (validated ASCII key), `DescriptorId`, `FieldId`, `DescriptorRef`, `DescriptorError` |
| `component` | `ComponentDescriptor` and `validate`, `ComponentCategory`, `ComponentClassification`, `ComponentDimension`, `RoleScope`, `DEFAULT_COMPONENT_DESCRIPTOR_KEYS`, `component_descriptor!`, asset-path and URL checks |
| `field` | `FieldDescriptor`, `FieldType`, `ReferenceContract` and `ReferenceImplementer`, `FieldVisibility`, `DescriptorValue`, `FieldAttribute` |
| `type_name` | `is_canonical_type_name`: dotted segments, type arguments, array suffixes, bounded nesting |
| `editor_icons` | `EditorIcons`: the `editor:` icon names a descriptor may use |

## Key types

- `ComponentDescriptor`: a component's id, key, name, dimension, role,
  required components, groups, layout hash, fields and enablement. With
  `authoring` it adds presentation: display name, category,
  classification, menu order, help URL, icon, selection base.
- `FieldType`: scalars, vectors, `Enum`, `AssetRef`, `EntityRef`,
  `ComponentRef`, `Reference` (a `ReferenceContract`), `Table`, `Array`,
  `Bytes` and `Custom`.
- `ComponentDimension`: `Any`, `Requires2D` or `Requires3D`; only `Any`
  attaches to a general node.
- `RoleScope`: `Any`, `Client` or `Server`, the roles of a game that a
  node or a component belongs to; `includes` answers for one role.

## Invariants and decisions

1. Ids are derived, never stored independently: `DescriptorId` is UUIDv5
   of `acacia://descriptor/{key}` and `FieldId` of
   `acacia://descriptor/{key}#field/{path}`. Node files and saves keep
   them, so neither derivation may change. `validate` rejects a
   descriptor whose id does not match its key.
2. `DescriptorKey::new` rejects empty, non-ASCII, padded and control
   characters, so a key always matches a lookup by its name.
3. A `ReferenceContract` names canonical types; each implementer's
   `type_id` is the xxHash64 of its full name, and implementers are
   strictly ordered by .NET UTF-16 ordinal order, so Rust and C# build
   byte-identical contracts.
4. `validate` also refuses duplicate field names and a descriptor in its
   own group; with `authoring` it checks the icon (an `EditorIcons` name
   or a normalized path under assets) and the help URL (absolute http(s)).
5. `authoring` is a tooling feature, which no game-linked edge turns on
   (`edge-feature-purity`); the runtime build carries no presentation
   fields and no serde for descriptors.
6. Without `std` the crate is `no_std` with `alloc`; the
   `std_instead_of_core` lint family keeps it so. No `unsafe` code.

## Dependencies

- External only: `uuid` (v5), `thiserror`, `xxhash-rust`; `serde` and
  `serde_json` with features.
- Dependents: `acacia-node`, `acacia-script-fields`, `acacia-script-host`, `acacia-script-rs`,
  `acacia-script-rs-derive`, `acacia-api-manifest`, `acacia-bindgen`,
  `acacia-runtime`, the domain crates that describe components (physics,
  rendering, particles, UI, navigation, terrain, ...), and the editor,
  import and project crates.

## Features

- `std` (default): `std` for `uuid` and `thiserror`.
- `serde`: serde for keys, ids and refs; `acacia-graph` turns it on.
- `authoring`: presentation fields, full descriptor serde (with unknown
  fields rejected), enum variants and values, `former_names`, and
  presentation checks. Turned on by `acacia-api-manifest` and the
  editor and import crates.

## Testing

- `src/tests/lib/` covers id derivation, key padding, groups, JSON round
  trips, the dimension field, role scopes, reference contracts (ordering against
  .NET ordinal order, closed generics, malformed names, contracts nested
  in arrays and tables) and presentation checks.
- Steps: `breadth.acacia-api-desc`.

## Entry points

- `default_descriptor_key_for_component` and
  `default_descriptor_ref_for_component`, shared by the node registry
  and the C# key table `acacia-bindgen` writes
  (`dotnet/Acacia/Shared/ComponentDescriptorKeys.g.cs`).
