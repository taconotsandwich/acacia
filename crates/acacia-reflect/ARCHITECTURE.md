# acacia-reflect

The component type registry: process-local ids for component types, their
layout and clone behaviour, the byte-level clone and drop glue of dynamic
components, and the components a component requires.

Package: `acacia-core`. Zone: runtime.

## Responsibilities

- Owns `ComponentTypeId` and `TypedComponentTypeId<T>`: one id per Rust
  type through `ComponentTypeId::of`, and dynamic ids through
  `ComponentTypeId::next_dynamic` for components that exist only as
  type-erased bytes, such as script slots.
- Owns `ComponentRegistry`, the table of `ComponentInfo` records that a
  world keeps, with typed and dynamic registration, enablement and the
  required-component relation in both directions.
- Owns `DropFn` and `CloneFn`, the byte-slice glue a dynamic component
  supplies, `CloneBehavior`, and `RequiredComponent`,
  `RequiredDefaultFn` and `RemovalPolicy`.
- Holds no world and no storage: `acacia-ecs` stores component values and
  reads this registry to do it.

## Layout

| Module | Responsibility |
|---|---|
| `component` | Re-exports the types below; the crate root re-exports them again |
| `src/component/type_id.rs` | `ComponentTypeId`, `TypedComponentTypeId`; the global type map, the id counters and the per-thread cache |
| `src/component/registry.rs` | `ComponentRegistry`: registration, lookup, enablement, required components |
| `src/component/info.rs` | `ComponentInfo` (`of`, `add_required`), `CloneBehavior`, `RemovalPolicy`, `RequiredComponent`, `RequiredDefaultFn` |
| `src/component/lifecycle.rs` | `DropFn` and `CloneFn` |

## Key types

- `ComponentTypeId`: an opaque `usize` wrapper with private field. Typed
  ids are even (`of`) and dynamic ids odd (`next_dynamic`), each from its
  own atomic counter; `from_raw` checks that an id was issued in this
  process, `from_raw_unchecked` wraps an untrusted FFI or wire id, `value`
  reads the value, and `is_dynamic` holds only for an issued odd id.
- `TypedComponentTypeId<T>`: a typed handle that lets hot systems look the
  id up once and pass it back to typed ECS accessors.
- `ComponentRegistry`: `register`, `get_or_register` and
  `register_typed_by_id` for Rust types;
  `register_by_id` and `get_or_register_by_id` for dynamic ids;
  `register_typed_enablement` and `register_dynamic_enablement`;
  `add_required`, `add_required_by_id`, `rebuild_required_by` and
  `required_by`.
- `ComponentInfo`: name, id, layout, optional drop and clone glue,
  `clone_behavior`, `byte_accessible`, enablement and the required
  components.
- `CloneBehavior`: what cloning an entity does with a component: `Copy`
  clones the value, `Skip` leaves the component off the copy,
  `SkipEntity` leaves the entity that holds it out of the copy, and
  `Never` refuses the clone.
- `RemovalPolicy`: `Prevent` (the default) blocks removing a required
  component while a dependent is present, `Cascade` also removes the
  dependent, `Warn` logs and allows it.
- `RequiredComponent`: the required id, its policy, and an optional
  `RequiredDefaultFn` that builds the default value; without one the
  requirement only governs removal.

## Invariants and decisions

1. Ids are unique within one process image and may differ between
   runs. Typed and dynamic ids use disjoint numeric ranges because a
   plugin dylib owns another copy of the counters, so a plugin-local
   typed id can never select a host dynamic column.
2. `register` and `register_by_id` panic on a duplicate id;
   `get_or_register` and `get_or_register_by_id` return the existing one.
3. `register_by_id` accepts only an issued dynamic id, and asserts that its
   drop and clone glue were built for the registered layout;
   `get_or_register_by_id` asserts the layout matches a prior
   registration.
4. Typed components carry no byte glue and are not `byte_accessible`;
   only dynamic registrations expose their bytes. A typed registration
   records the `CloneBehavior` its caller passes; `register_typed_by_id`
   records `Copy`; `register_by_id` records `Copy` with clone glue and
   `Never` without it.
5. `DropFn::call` and `CloneFn::call` assert the slice length and
   alignment against their layout.
6. No `unsafe` code (`forbid(unsafe_code)`); the crate is `no_std` with
   `alloc` when `std` is off.

## Dependencies

- No workspace crates. External: `hashbrown` and `spin`.
- `acacia-ui-api` reaches it through `acacia-core`, and
  `dependency_contract` limits that crate's first-party closure to
  `acacia-api-desc`, `acacia-binary`, `acacia-core`, `acacia-curve`,
  `acacia-derive`, `acacia-ecs`, `acacia-events`, `acacia-profiler`, this
  crate and `acacia-value`.
- Dependents: `acacia-core`, which re-exports every public type and the
  `component` module, so `acacia-ecs` and the rest of the engine use it
  through `acacia-core`; `acacia-animation3d` with its optional
  dependency, for `RemovalPolicy`.

## Features

- `std` (default): the type map uses the std `HashMap` behind a std
  `Mutex` and `OnceLock`, and `ComponentTypeId::of` keeps a per-thread
  cache. Without it the map is a `hashbrown` map behind a `spin` lock and
  there is no per-thread cache. `acacia-core` turns it on from its own
  `std`.

## Testing

- `src/tests/component/mod.rs`: id identity and thread consistency, the
  disjoint dynamic range, registration round trips and duplicate panics,
  layout and glue checks, required components and the reverse map, and
  the recorded clone behaviour.
- `breadth.acacia-reflect`.

## Entry points

- `ComponentTypeId::of` and `ComponentTypeId::next_dynamic`.
- `ComponentRegistry`, which `acacia-ecs` holds per world.
