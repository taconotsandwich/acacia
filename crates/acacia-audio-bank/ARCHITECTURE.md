# acacia-audio-bank

Audio banks: the control thread's registry of loaded clips, events, source
graphs, snapshots, language documents and surface materials, with the
residency leases that keep them loaded and the sample budget they are
charged to.

Package: `acacia-audio`. Zone: runtime.

## Responsibilities

- Owns `AudioBanks`, named banks of immutable asset versions, their
  pinning, unload, least-recently-used trim and inspection.
- Resolves an asset reference to a bank entry or a resident original
  asset id, and the language a language document means.
- Retains, through leases, every bank holding what an event or graph
  references, transitively.
- Loads clips from paths or bytes through `acacia-audio-codec` with the
  peak memory reserved before decoding.
- Runs on the control thread only; it holds no voices and does no mixing.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `AudioBanks`, `AudioBank`, `AudioBankInfo`, `MAX_AUDIO_BANKS`, `MAX_AUDIO_BANK_ASSETS`; create, find, list, trim; what a call on one bank does; `AudioBanksInternal` |
| `asset` | `AudioBankAsset` (one variant per kind, under its original `AssetId`) and `AudioBankAssetKind` |
| `entries` | Insert, look up, remove and `resolve` entries; resident assets shared across banks |
| `dependencies` | `retain_locked`: walks an asset's references and leases the banks holding them |
| `residency` | `AudioBankLease`, `retain` |
| `language` | The selected language and the switch between languages |
| `loading` | `AudioBankLoadOptions`, `load_clip` and `load_clip_bytes` |
| `inspection` | `AudioBankAssetInspection` |
| `engine` | `load_clip_bytes`, which decodes a clip into a bank for the C ABI |

## Key types

- `AudioBanks<H: ControlHost>`: a cloneable handle to one registry
  behind a mutex, shared by the playback admission and the event asset
  resolver of a device's state. Generic over the host so source graphs
  keep their host type.
- `AudioBankAsset`: an immutable loaded version, kept with its original
  identity so imported definitions keep their ordinary references inside
  a bank.
- `AudioBankLease`: retains one bank and its entries until dropped.
- `AudioBanksInternal`: what `acacia-audio-device`, `acacia-audio-event`
  and `acacia-audio-ffi` (and the `fixture` of
  `acacia-audio-mixer-control`) call on a registry: `new`, `admit`,
  `entry`, `switch_language`, `retain_references`, `inspect`, and every
  call that takes an `AudioBank` (`info`, `set_pinned`, `unload`,
  `insert`, `asset`, `load_clip`, `retain`), `memory`, `language` and
  `resolve`.
- `AudioBank`: the handle of one bank. Its script methods are
  `AudioBankScriptExt` in `acacia-audio-device`, which owns the registry
  a script's calls reach.

## Flow

The device state (`crates/acacia-audio-device/src/state.rs`) builds the
registry on its `AudioMemory`. A caller
creates a bank, then inserts loaded assets or loads clips into it. When an
event or graph starts, `retain_references` follows its references
(`AssetReferences` of the event or graph definition) through the registry and
returns leases on every bank they live in. `resolve` answers each
reference with a bank entry, or `None` to leave it to the asset server.
`unload` waits for leases; `trim` drops unpinned, unleased banks oldest
first until the target residency is met.

## Invariants and decisions

1. Bank capacity is bounded (`MAX_AUDIO_BANKS`, `MAX_AUDIO_BANK_ASSETS`);
   names are unique and charged to `AudioMemory`, like the tables.
2. One identity, one version: banks may share an asset version, but never
   publish conflicting versions of one id or several entry names for it.
3. Unloading releases references only. Voices and clips held elsewhere
   stay valid and stay charged to the sample budget until their last
   owner drops them.
4. A pinned bank is never trimmed; explicit unload of a leased bank is
   pending until the last lease drops, and further leases and inserts
   are refused meanwhile.
5. Dropping a lease takes the registry lock and may reclaim assets, so it
   never happens in a DSP callback. `switch_language` returns the
   leases for the chosen language and the caller drops the old ones
   outside the lock.
6. A language switch succeeds only if every resident language document's
   asset in that language is resident; on failure the selection stands.
7. Loading never trusts an advertised length: buffered decoding needs
   `max_frames`, the reservation covers staging and both PCM copies, and
   an error leaves no entry behind.
8. Every refusal is `AudioError::InvalidParameter` named `audio bank`,
   built by `invalid`, which `acacia-audio-ffi` reuses for its own bank
   refusals.

## Dependencies

- `acacia-audio-core` (clips, memory, tables), `acacia-audio-clock`
  (`ControlHost`), `acacia-audio-codec` (decoding),
  `acacia-audio-event-model`, `acacia-audio-source-graph`,
  `acacia-audio-mixer` (snapshots), `acacia-audio-spatial` (surface
  materials), `acacia-core`, `acacia-loader` (handles).
- Dependents: `acacia-audio-device`, `acacia-audio-event`,
  `acacia-audio-mixer-control`, `acacia-audio-ffi`, `acacia-audio`.

## Features

- `wav`: byte-backed WAV clips keep their metadata when a bank loads
  them. Turned on by the `wav` features of `acacia-audio-device` and
  `acacia-audio-ffi`.
- `vorbis`, `flac`, `mp3`, `opus`, `qoa`: the matching
  `acacia-audio-codec` decoders, for the bank loading tests.
- `test-support`: makes the internal modules public for cross-crate
  tests; `acacia-audio-device` and `acacia-audio-event` turn it on.

## Testing

- Unit tests in `src/tests/` (`banks`, `banks/*`, `bank_loading`,
  `asset`, `language`). Test builds install `ThreadCountingAllocator` as
  the global allocator, so `storage` and `dependency_memory` compare
  retained allocations with the memory the registry reports. `asset`
  pins which clip fields, allocations and document values make two
  loaded assets the same version; `language` pins the selected language,
  the language inspection and which documents a switch consults;
  `banks/trim` pins that a resolve makes its banks the last trimmed.
  Each trim with a candidate first checks that an idle bank's unload
  frees it, so a registry that keeps removed banks fails the test rather
  than trimming forever.
- Steps: `breadth.acacia-audio-bank.full`
  (every codec), and the `isolation.audio-default-lint`,
  `isolation.audio-2d-lint`, `isolation.audio-3d-lint`,
  `isolation.audio-ffi-lint` and `isolation.audio-wasm-lint` steps.

## Entry points

