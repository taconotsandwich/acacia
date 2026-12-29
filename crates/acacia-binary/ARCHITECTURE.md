# acacia-binary

The runtime value tree and the hand-written binary codecs that loader
formats, persistence documents and baked assets share. Runtime crates use
`Value` and `Table` without carrying a text-format parser.

Package: none. Zone: runtime.

## Responsibilities

- Owns `Value` (string, integer, float, boolean, datetime, array, table)
  and `Table`, a `BTreeMap` of names to values, with serde conversion
  through `to_value` and `from_value`.
- Owns `binary_io`: little-endian, length-prefixed, bounds-checked
  primitive reads and writes, as free functions and as `ByteWriter` and
  `ByteReader`.
- Owns `binary_value`, the tagged encoding of a `Value` tree, and
  `typed_payload`, the postcard envelope of `.acaciadata` baked payloads.
- Owns `BinaryError`.
- Holds no I/O and depends on no workspace crate, so crates that only read
  binary data do not pull in `acacia-loader`, which would form a cycle.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `BinaryError`; re-exports the value types |
| `value` | `Value`, `Table`, `ValueError`, `u64_to_value`, `value_to_u64`, `f32_to_decimal_f64`, `f32_to_value`, `to_value`, `from_value`; the serde bridges in `src/value/ser.rs` and `src/value/de.rs` |
| `binary_io` | `checked_u16_len`, `checked_u32_len`, the `read_*` and `write_*` functions, `ByteWriter`, `ByteReader` |
| `binary_value` | `encode`, `encode_table`, `decode`, `decode_table`, `ValueDecode`, `EntryResolver` |
| `typed_payload` | `encode`, `decode`, `decode_prefix` |
| `src/script.rs` | Explicit opt-in script API re-exports (`Table`, `Value`) |

## Key types

- `Value`: one node of the tree; the `as_*` accessors and `get` read it,
  and `u64_to_value`/`value_to_u64` share the exact full-range `u64` encoding
  (`Integer` up to `i64::MAX`, decimal `String` above).
- `BinaryError`: `Deserialize` for a short or malformed buffer,
  `Serialize` for a rejected value, `Length` for a length that does not
  fit its prefix.
- `ByteReader`: a cursor over a byte slice; `read_count` refuses a count
  that the remaining bytes cannot hold at a minimum element size.
- `ValueDecode`: decodes one tagged value; with an `EntryResolver`, a
  string can be an index into a shared entry table, which the node
  binary format of `acacia-node` uses.

## Invariants and decisions

1. Every reader checks the remaining bytes before it reads, so a
   truncated buffer is a `BinaryError` and never a read past its end.
   Every length-prefixed writer returns `Length` and leaves the buffer
   unchanged when the length does not fit.
2. `binary_value` writes a magic, a version and one value. Table keys are
   written in ascending order, so a logical value always encodes to the
   same bytes; decoding refuses a bad magic or version, an unknown tag,
   duplicate or unsorted keys, nesting past 64 levels and trailing bytes.
   The writer refuses the same depth.
3. `typed_payload` uses a distinct magic from `binary_value`, so the
   wrong decoder fails at the header; it checks the stored type name
   before it decodes. `decode_prefix` leaves the body unread for a
   versioned consumer.
4. No `unsafe` code (`forbid(unsafe_code)`); `no_std` with `alloc` when
   `std` is off.

## Dependencies

- No workspace crates. External: `postcard`, `scroll`, `serde`,
  `thiserror`.
- `acacia-ui-api` reaches it through `acacia-ecs`, and
  `dependency_contract` limits that crate's first-party closure to a set
  that includes this crate.
- Dependents: over a hundred crates, among them `acacia-loader`,
  `acacia-ecs`, `acacia-node`, `acacia-asset`, `acacia-app` and most
  domain crates.

## Features

- `std` (default): `std` in `postcard`, `serde` and `thiserror`.
- `typed-payload-encoding`: compiles `typed_payload::encode`; decoding
  is always present.
- `authoring`: turns on `typed-payload-encoding`. The authoring features
  of most domain crates forward to it.

## Testing

- `src/tests/value/mod.rs`, `src/tests/binary_io/` (with
  `contracts.rs` and `cursors.rs`), `src/tests/binary_value/` (with
  `golden.rs` and `tags.rs`) and `src/tests/typed_payload/` (with
  `golden.rs`): golden bytes, tag coverage, bounds and round trips.
- `breadth.acacia-binary`.

## Entry points

- `binary_value::encode_table` and `binary_value::decode_table`.
- `typed_payload::encode` and `typed_payload::decode`.
- `to_value` and `from_value`.
- `script`: opt-in script surface re-exporting `Table` and `Value`.
