# acacia-net-derive

The procedural macros of `acacia-net`: message and replication derives,
the C#-compatible wire derives, and the `network_methods`, `server_rpc` and
`client_rpc` attributes for native script RPCs.

Package: `acacia-networking`. Zone: runtime.

## Responsibilities

- Generates impls whose paths start at `paths::NET` (and
  `paths::SCRIPT_API` for `network_methods`):
  `::acacia::__private::net` and `::acacia::__private::script` in a crate
  whose `Cargo.toml` names the `acacia` facade (a game), `::acacia_net::__private` and
  `::acacia_script_rs::__private` in any other. `acacia-script-rs-derive`
  picks its root by the same reading of the manifest. Emits no unsafe code
  (`#![forbid(unsafe_code)]`).

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `NetMessage`, `Replicated`, the shared attribute parsing |
| `net_wire`, `net_serializable` | `NetWire` (named-field struct or fieldless enum; `#[net_wire(flags)]` gives `NetFlags`) and `NetSerializable` (a hand-written codec): wire codecs and RPC signature |
| `network_methods` | The attribute on a nongeneric inherent impl: `ScriptRpcMethods` plus a `send_<method>` per RPC; the error of a misplaced `server_rpc` or `client_rpc` |
| `paths` | `NET` and `SCRIPT_API`, the roots every expansion names, chosen by whether the expanded crate names the facade |

## Key types

- `NetMessage`: `MessageTypeId::from_path` over `module_path!()` and the
  name, or `from_type_name` over `Namespace.Type` with
  `#[net_message(namespace = "...")]` to share a C# type's id. Fields use the same NetWire codec as RPCs.
- `Replicated`: 1 to 64 named fields; `wire_id`, full encode and decode,
  `encode_delta` and `apply_delta` over a little-endian changed-field
  bitmask and postcard values, through `take_bounded_value` and its peers
  returning `ReplicationCodecError`.
- `server_rpc` and `client_rpc`: mark the RPCs of a `network_methods` impl.

## Invariants and decisions

1. Ids hash names, never `std::any::TypeId`: separately built peers on
   other hosts must agree. Each id is computed once into a `OnceLock`.
2. `NetWire` names fields in PascalCase, the C# names, unless
   `#[net_wire(name = "...")]` says otherwise. `NetWire` and
   `NetSerializable` emit NetWire methods that share one reader or writer.
   `#[net_wire(payload)]` omits the RPC shape for message fields and generic envelopes.
3. `network_methods` refuses a predicted RPC without `require_owner`, two
   directions on one method, an unknown client target, and a
   `send_<method>` the impl already defines.
4. `network_methods` expands first, reads `server_rpc` and `client_rpc` by
   name and removes them, so they need no import there. One that expands by
   itself is misplaced and is a compile error.

## Dependencies

- `syn`, `quote`, `proc-macro2`. Dependent: `acacia-net`, which
  re-exports every macro (`Replicated` with `replication`, the three RPC
  attributes with `native-script-replication`).

## Testing

- `src/tests/` per module; `acacia-net` runs the expansions in
  `crates/acacia-net/tests/integration/replication/derive.rs`,
  `crates/acacia-net/tests/integration/net_core/net_serializable.rs`.
- Step: `breadth.acacia-net-derive`.

## Entry points

- The derives above and the `network_methods`, `server_rpc` and
  `client_rpc` attributes.
