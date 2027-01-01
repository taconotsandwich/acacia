# acacia-storage

A game's save slots, options, and persistence schema registry: typed and raw
`SaveSystem`, `Options`, and `PersistenceRegistry` over a key-value
`PersistenceBackend`, plus the document formats and optional protection layer.

Package: `acacia-persistence`. Zone: runtime.

## Responsibilities

- Owns the save slot document (`ACSV`) and the options document
  (`ACOP`) and their binary encodings, keyed into a backend as one
  `saves/<name>.bin` file per named slot and one `options.bin`.
- Owns the backends: the file system, browser `localStorage` on wasm32,
  a console SDK seam, and a protecting wrapper.
- Provides typed save and options operations via `acacia-tree`, raw byte
  ones for the C ABI and script seam, options change notifications, and
  `PersistenceRegistry`.
- Installs nothing in a world. `acacia-runtime` builds `SaveSystem`,
  `Options`, and `PersistenceRegistry` from the project's persistence
  settings and inserts them as resources.

## Layout

| Module | Responsibility |
|---|---|
| crate root (`src/lib.rs`) | `PersistenceBackend`, `SaveSystem` (typed, raw, async, and auto-save slot ops), re-exported `acacia-core` persistence types, key validation, shared magic and end checks |
| `saves` | Slot keys, the save document codec with its data version and thumbnail, slot listing and the slot limit; `SaveDocument`, `SavePayload`, `SaveThumbnail` and `SaveSlotInfo` come from `acacia-core` |
| `worker` | `Worker`: one store's `acacia-persistence` thread, started by the first async operation, that runs the store's async operations and completes their `SaveTask<T>` handles; where the thread cannot start each runs on the caller, and on wasm32 they wait in the queue until `flush` runs them on its caller. `Outcome` hands a result to one task, or a copy to each of many |
| `options` | `Options`, `OptionsDocument`, `OptionsEntry`: typed and raw options over `options.bin`, read once into a cache and written behind it on the store's worker, change listeners, and the change queues of Rust and C# |
| `registry` | `PersistenceRegistry`: registered options and save `PersistenceTypeSchema` catalog |
| `backend_fs` | `FilesystemBackend`: one file per key under a root; `for_app` picks the platform data directory |
| `backend_local_storage` | `LocalStorageBackend` (wasm32) and `browser_storage_prefix`: base64 values under an `acacia:<app>:` key namespace |
| `backend_console` | `ConsolePersistenceProvider` and `ConsoleSdkBackend`, the seam a console SDK implements |
| `backend_protected` | `ProtectedBackend`, `PersistenceProtection`, `PersistenceEncryption`, `PersistenceIntegrity` |
| `clock` | Save and options timestamps, from `js_sys` on wasm32 |

## Key types

- `SaveSystem`: an `Arc` over one backend plus the slot limit, the
  store's `Worker` and its `Options`; cheap to clone and a `Resource`.
  Every slot call checks the slot name with `validate_slot_name` before
  touching the backend, and a write to a slot the store does not hold yet
  fails with `SlotLimitReached` once it holds `max_save_slots`. A typed
  write records `T::VERSION` as the save's data version and a typed read
  hands it back; the tree read runs the type's `Upgradable` hook with that
  version and then `on_after_load`, the migration a game writes for an
  older save. `flush` waits for the async operations started before it.
- `Options`: the store's options, a `Clone + Resource` that
  `SaveSystem::options` hands out; every clone shares one cache, the
  unwritten saves, the change listeners, and the change queues of Rust
  and C#. `save`, `reset` and `reset_field` return the
  `SaveTask<()>` of the write that carries them.
- `PersistenceRegistry`: a `Clone + Resource` holding sorted
  `PersistenceTypeSchema` records for options and save types.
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
2. Decoding is strict: wrong magic, an unknown format version, a
   negative data version, a thumbnail flag other than 0 or 1 or a
   thumbnail whose pixels do not match its size, a duplicate metadata key
   or options type id, or trailing bytes is an error. The document's data
   version is the game's, not the engine's: a newer one is refused by the
   tree read, through the type's `$version`. The byte layouts are pinned
   by golden fixtures shared with the C# suite.
3. `FilesystemBackend::write` uses `acacia_paths::durable_fs::atomic_write`,
   so a crash leaves either the prior save or the complete replacement.
4. Options live in one document, read once when the store is built;
   reads come from that cache and never touch the backend or write, and a
   type never saved reads as its default. A failed read is kept: every
   read and save returns it, so nothing overwrites the file. A save
   updates the cache at once and joins the write waiting to start, or
   queues one; that write lays every unwritten save over the document as
   the backend holds it then, so types another process saved stay as it
   left them. A failed write fails every save it carries, keeps them
   unwritten for the next write, and counts once in `take_failed_writes`.
   Each save, from Rust or C#, queues its type in both change queues.
   `dispatch_changes` runs a listener once for a queued type with the
   options as they are then, with no lock held, so a listener may save or
   unsubscribe; a save it makes waits for the next call.
5. `ProtectedBackend` frames each value with a magic tag, flags, a 12-byte
   nonce and the payload, AES-256-GCM encrypted and HMAC-SHA256 tagged as
   configured. A frame whose flags ask for a protection the reader is not
   configured with is refused, as is any bad tag. Protection with an
   empty secret is refused.
6. A slot name is 1 to `MAX_SLOT_NAME_LEN` lowercase ASCII letters,
   digits, `-` and `_`, so two names never fold into one file on a
   case-insensitive file system. `list_slots` ignores keys under `saves`
   that are not a valid name with `.bin`, and returns slots in name
   order.
7. A store's async operations run on its own worker, one at a time in the
   order they started, so none overtakes an earlier one on the same slot,
   whichever of Rust and C# started them. Dropping a task detaches it: the
   operation still runs. An operation that panics fails its task with
   `WorkerPanicked` and the worker goes on. `flush` gives up after its
   timeout with `FlushTimedOut`, naming the operations left. The thread
   ends once the store is dropped and its queue is empty. On wasm32 there
   is no thread: operations stay queued, so the options saves of one frame
   merge into one write, and `flush` runs them in order on its caller,
   stopping before the one that would start past its timeout. The timeout is
   measured with `web_time::Instant`: `std`'s panics on wasm32.
8. The worker also keeps the error of every failed async write and
   delete, the latest `MAX_FAILED_WRITES`, until `take_failed_writes`, so
   a failure whose task was dropped still reaches the owner's log.
9. `tick_auto_save` runs the auto-save callbacks on its caller, never
   under the auto-save lock, so a callback may configure auto-save again:
   `on_started` before the payload is built, then `on_completed` or
   `on_failed` once on the first tick after the write ends, or at once
   when building or starting it fails. A write's end reaches only the
   configuration that started it, and a callback that configures
   auto-save again stops the tick from starting a write under the old one.

## Dependencies

- `acacia-core` (`PersistenceError`, `SaveDocument`, `SavePayload`,
  `SaveThumbnail`, `SaveSlotInfo`, `SaveMetadata`, `SaveReadResult`,
  `validate_slot_name`, `PersistenceTypeSchema`, `Resource`),
  `acacia-binary` (`binary_io`), `acacia-paths` (`data_dir`, `durable_fs`),
  `acacia-tree` (`TreeObject`, `LoadMode`). External: `aes-gcm`, `hmac`,
  `sha2`, `uuid` (nonces), `web-time`; `web-sys`, `js-sys` and `base64`
  on wasm32.
- Dependents (each via `acacia-persistence` unless noted): `acacia-runtime`,
  `acacia` (re-exports `acacia-core` types only), `acacia-build`,
  `acacia-persistence-ffi`, `acacia-persistence-editor` (tests).

## Testing

- `src/tests/` mirrors the modules. `src/tests/saves/golden.rs` and
  `src/tests/options/golden.rs` compare encodings against
  `testdata/serialization/storage/`, whose payloads are the C#-written
  trees in `testdata/serialization/persistence/`;
  `ACACIA_UPDATE_SERIALIZATION_FIXTURES` rewrites them.
- Steps: `breadth.acacia-storage`, `fast.runtime-persistence-tests` (Rust
  script saves/options), `web.project-tests-managed-saves` (C# in browser).
- Bench: `benches/save_games.rs` (`save-games`) counts slot writes/reads
  (protected or not), slot listing and per-frame options/auto-save calls.

## Entry points

- `SaveSystem::new`, `filesystem`, `desktop`, `desktop_with_protection`,
  `options`, and, on wasm32, `browser`; `PersistenceRegistry::new`.
