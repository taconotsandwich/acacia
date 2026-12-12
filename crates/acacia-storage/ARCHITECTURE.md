# acacia-storage

A game's save slots and options on disk: `PersistenceManager` over a
key-value `PersistenceBackend`, the save and options document formats,
and the optional encryption and integrity layer.

Package: `acacia-persistence`. Zone: runtime.

## Responsibilities

- Owns the save slot document (`ACSV`) and the options document
  (`ACOP`) and their binary encodings, keyed into a backend as one
  `slot_` file per slot under `saves` and one `options.bin`.
- Owns the backends: the file system, browser `localStorage` on wasm32,
  a console SDK seam, and a protecting wrapper over any of them.
- Treats save payloads and options trees as opaque bytes; the scripting
  layers decide what they hold.
- Installs nothing in a world. `acacia-runtime` builds the manager from
  the project's persistence settings and inserts it as a resource.

## Layout

| Module | Responsibility |
|---|---|
| crate root (`src/lib.rs`) | `PersistenceBackend`, `PersistenceManager` and its constructors, `PersistenceError`, key validation, shared magic and end checks |
| `saves` | `SAVE_SCHEMA`, the save document codec, slot listing; `SaveDocument` and `SaveSlotInfo` come from `acacia-core` |
| `options` | `OptionsDocument` and `OptionsEntry`: one document holding every options type by its `u64` type id |
| `backend_fs` | `FilesystemBackend`: one file per key under a root; `for_app` picks the platform data directory |
| `backend_local_storage` | `LocalStorageBackend` (wasm32): base64 values under an `acacia:<app>:` key namespace |
| `backend_console` | `ConsolePersistenceProvider` and `ConsoleSdkBackend`, the seam a console SDK implements |
| `backend_protected` | `ProtectedBackend`, `PersistenceProtection`, `PersistenceEncryption`, `PersistenceIntegrity` |
| `clock` | Save and options timestamps, from `js_sys` on wasm32 |

## Key types

- `PersistenceManager`: an `Arc` over one backend plus the slot limit;
  cheap to clone and a `Resource`. Every slot call checks the index
  against `max_save_slots` before touching the backend.
- `PersistenceBackend`: `read`, `write`, `delete` and `list_keys` over
  relative keys. `FilesystemBackend` reads a missing key as `None` and
  deletes it quietly.
- `PersistenceProtection`: the encryption and integrity choice and a
  32-byte key, the SHA-256 of a secret that `from_env` reads from a named
  environment variable.

## Invariants and decisions

1. Keys are relative paths of normal components only; an absolute key,
   `..` or an empty key is `PersistenceError::InvalidKey`, so a key never
   leaves the backend root.
2. Decoding is strict: wrong magic, an unknown format version, a save
   schema other than `SAVE_SCHEMA` (`UnsupportedSchema`), a duplicate
   metadata key or options type id, or trailing bytes is an error. The
   byte layouts are pinned by golden fixtures shared with the C# suite.
3. `FilesystemBackend::write` goes through
   `acacia_paths::durable_fs::atomic_write`, so a crash leaves either the
   prior save or the complete replacement.
4. Options live in one document: saving or resetting one type rewrites
   it, and resetting the last type deletes it.
5. `ProtectedBackend` frames each value with a magic tag, flags, a 12-byte
   nonce and the payload, AES-256-GCM encrypted and HMAC-SHA256 tagged as
   configured. A frame whose flags ask for a protection the reader is not
   configured with is refused, as is any bad tag. Protection with an
   empty secret is refused.
6. `list_save_slots` ignores keys that do not parse as slots or lie past
   the slot limit, and returns slots by index.

## Dependencies

- `acacia-core` (`SaveDocument`, `SaveSlotInfo`, `Resource`),
  `acacia-binary` (`binary_io`), `acacia-paths` (`durable_fs`).
  External: `aes-gcm`, `hmac`, `sha2`, `uuid` (nonces), `dirs`; `web-sys`,
  `js-sys` and `base64` on wasm32.
- Dependents, each through its `acacia-persistence` feature unless
  noted: `acacia-runtime`, the `acacia` facade (re-exported as
  `persistence`), `acacia-build` (parses the protection names a build
  bakes in), `acacia-acceptance`; `acacia-persistence-ffi`;
  `acacia-script-rs` (`persistence`); `acacia-persistence-editor` in
  tests.

## Testing

- `src/tests/` mirrors the modules. `src/tests/saves/golden.rs` and
  `src/tests/options/golden.rs` compare encodings against
  `testdata/serialization/storage/`, whose payloads are the C#-written
  trees in `testdata/serialization/persistence/`;
  `ACACIA_UPDATE_SERIALIZATION_FIXTURES` rewrites them.
- Steps: `breadth.acacia-storage`; `fast.script-rs-persistence-tests`
  runs Rust script saves and options against a real store.

## Entry points

- `PersistenceManager::new`, `filesystem`, `desktop`,
  `desktop_with_protection` and, on wasm32, `browser`.
