# acacia-loader

The runtime asset loading system: `AssetServer` with typed handles,
catalogs mapping ids and keys to content groups, providers fetching group
bytes, `AssetLoader` decoders, dependency tracking, hot reload, eviction
under a memory budget, and the binary formats a packed game boots from.

Package: `acacia-core`. Zone: runtime.

## Responsibilities

- Owns `AssetServer`: loader registration and the type names it holds, catalogs, providers, handle
  issue, loading, reloading, release, eviction and `AssetEvent`s.
- Owns `Handle<T>` and `UntypedHandle`, which carry the `AssetState` from
  `acacia-core` and a logical reference count, and `GroupHandle` for the
  progress of a batch.
- Owns the `AssetLoader` trait with `BytesLoader`, `TextLoader` and
  `FloatCurveLoader` (`acacia-curve`'s `FloatCurve`); the `Catalog` trait
  with `ComposableCatalog`, `BinaryCatalog` and, with `authoring`, `TomlCatalog`;
  the `AssetProvider` trait with `MemoryProvider`, `PackedMemoryProvider`,
  `LocalProvider`, `AsyncAssetProvider` off `wasm32` and `HttpProvider` with `http`.
- Owns eviction (`PriorityTier`, `LruPool`, `AssetMemoryConfig`,
  `MemoryPressureEvent`) and the resident memory census
  (`ResidentFootprint`, `ResidentMemory`, `ResidentMemorySnapshot`).
- Owns `AssetLoaderPlugin`, the `RuntimeManifest` codec,
  `StartupWorldPaths`, the one rule from a world's source file to its packed
  file, and `ContentImage`, the content blob booted by generated `no_std` hosts.

## Layout

| Module | Responsibility |
|---|---|
| `server` | `AssetServer`, `AssetEvent`; child modules `core` (handle issue), `loading` (load path and dependencies), `reload`, `residency` (release and eviction), and under `authoring` `project_imports` (dependency-first project import refreshes over `published_outputs`, the dependencies every mount leaves out, `set_dropped_dependencies`, and the asset types direct requests treat as `NotFound`, `set_dropped_asset_types`, both fixed once imports are mounted) |
| `handle` | `Handle`, `UntypedHandle` and the payload slot; `src/handle/create.rs`, `src/handle/erased.rs` |
| `loader` | `AssetLoader`, `LoadContext`, `Bytes`, `Text` (private payload fields behind accessors) and their loaders; `FloatCurveLoader` (`std`); `ArtifactReader` |
| `catalog`, `binary_catalog`, `compress` | Catalog trait, layering, TOML catalog; packed catalog codec; group compression |
| `provider` | Provider traits and implementations; `src/provider/group_reads.rs` shares overlapping reads of one group file |
| `eviction`, `memory` | Priority tiers, the unreferenced pool and the budget; footprints and the allocation ledger in `src/memory/ledger.rs` |
| `group_handle`, `plugin`, `error` | `GroupHandle`; `AssetLoaderPlugin` and its systems; `AssetError` |
| `hot_reload` (`hot-reload`), `development` (`development`) | `HotReloadRequest`, `hot_reload_system`; `DevelopmentCatalog`, `DevelopmentProvider`, exact-target import snapshot mounts over `published_outputs` (`mount_project_imports`, rejecting absent manifests while accepting published empty ones) and the published objects of loads that did not decode (`decode_failures`) in `src/development/project_import.rs` |
| `binary_manifest`, `startup_world`, `content_image` | `RuntimeManifest` (carrying `project_name` and decoupled `save_name`), `GraphicsManifest`, `RendererManifest` (baked renderers, defaults, `BakedQualityLevel`s); `StartupWorldPaths`, `StartupWorldError`; `ContentImage`, `ContentImageBuilder` |
| `inspection`, `registry` | The `acacia.loader` inspection provider, which `AssetLoaderPlugin` registers under `std`; private maps and queues |
| `engine`, `src/script.rs` | Cross-crate `register_stand_in_loader`, `require_loader`, `asset_error_from_binary` and `handle_*` loader-internal helpers; explicit opt-in script API re-exports |

## Key types

- `AssetServer`: every method takes `&self`, because the server is a
  resource many systems share. Provider-backed loads run on its own
  Tokio runtime with `async-loading` and synchronously without it.
- `Handle<T>`: an `Arc`-backed pointer. Its `ref_count` is a logical
  count separate from the `Arc`'s; at zero the asset becomes an eviction
  candidate, and its data stays until evicted. `get` returns an `Arc<T>`,
  so a reader keeps its data across a reload; transitions publish data
  before storing `Loaded`.
- `UntypedHandle`: the erased handle. `store_into` writes a typed handle
  into a caller's `Handle<T>` slot, so a script plugin image that cannot
  name `T` here never clones or drops a `Handle<T>` of its own layout.
- `CatalogEntry`: asset id, type name, content group, offset, compressed and uncompressed sizes, dependencies, keys
  and labels. Its `GroupDescriptor` names the group file, compression and `always_loaded`.
- `ResidentMemorySnapshot`: decoded payload allocations classed as
  pinned, referenced or unreferenced; not process or GPU memory.

## Flow

`load` claims the id under one lock, so concurrent callers share one
handle and start one load. A fresh handle goes to Loading; the catalog
resolves the entry and its group, the loader registered for the type is
chosen, and the first provider whose `can_serve` holds fetches the
group. The entry is cut out of the group, decompressed and decoded by
the loader. The catalog's dependencies start with the asset, those the
loader records in `LoadContext` when it has decoded; a parent with pending
dependencies is parked and becomes Loaded when all of them load, Failed if
one fails. In `EarlyUpdate`, `asset_tick_system` settles parked loads until
none is left that can and sends the drained `AssetEvent`s into the world,
and `ref_count_cleanup_system` runs `enforce_memory_budget` every 30 frames.

## Invariants and decisions

1. A missing catalog entry, group, loader or provider, or a catalog type other than the requested one, fails the
   handle with an `AssetError` and sends `AssetEvent::Failed`. A stand-in loader serves a type only while it has no
   loader of its own and nothing requires one, whatever the order they register in.
2. Extraction checks the entry's offset and sizes against the group
   record before and after decompression, so a corrupt group is an
   error, as are the packed catalog, the runtime manifest or the content
   image with a bad magic, an unknown version or trailing bytes. Without
   `lz4` or `zstd`, a group with that compression fails to decompress.
3. Providers are asked in order and the first that holds the entry
   wins. `HttpProvider` claims every entry, so it belongs last.
   `ComposableCatalog` resolves an id to the last catalog added.
4. A reload keeps the loaded data until the reloaded payload and its
   dependencies are ready, then swaps it in one step; import refreshes
   reload dependencies before dependents. A failed reload sends
   `ReloadFailed` and leaves the old data live.
5. Eviction takes only Loaded, unreferenced assets with no live reader
   that no loading or loaded asset depends on: Low, then Normal, then
   High, oldest first within a tier. Critical assets, by default an
   `always_loaded` group's, are never evicted.
6. `budget_mb` of 0 means no total budget; `unreferenced_pool_mb` (256
   by default) caps the unreferenced pool. Overshoot eviction cannot
   clear sends `MemoryPressureEvent` each time the overshoot changes.
7. The registry hands out clones and snapshots, never guards, so no lock
   outlives its call while the server calls back into itself.
8. No `unsafe` code (`forbid(unsafe_code)`). Without `std` the crate keeps
   handles, loaders, `RuntimeManifest`, `StartupWorldPaths`, `ContentImage`
   and the memory types; the server, catalogs, providers and eviction need `std`.

## Dependencies

- Workspace: `acacia-engine-identity`; `acacia-core`, `acacia-ecs`,
  `acacia-app`, `acacia-asset`, `acacia-binary` and `acacia-curve` without
  default features; `acacia-inspection` with `std`. External: `serde`,
  `thiserror`, `uuid`, and by feature `tracing`, `hashlink`, `arc-swap`,
  `dashmap`, `flume`, `lz4_flex`, `zstd`, `toml`, and off `wasm32`
  `tokio`, `reqwest`, `ureq` and `webpki-root-certs`.
- Edge feature purity (`crates/acacia-engine-packages/src/feature_sync/contracts/edge_feature_purity.rs`)
  flags a game-linkable edge that turns on `authoring` here.
- Dependents: about a hundred crates: `acacia-node`, `acacia-image`,
  domain plugins, importers, `acacia-runtime` and the editor crates.

## Features

- `std` (default): the server, catalogs, providers, eviction, the plugin
  and inspection.
- `async-loading` (default): provider fetches on a Tokio runtime.
- `lockfree-handles` (default): an `arc-swap` payload slot; off, a
  `parking_lot` lock (`spin` without `std`). `concurrent-registry`
  (default): `dashmap` maps and `flume` queues; off, one lock per map.
  Runtime edges take `default-features = false` with `std`, which is
  where these two are switched.
- `authoring`: TOML catalogs, compression, `ContentImageBuilder`, the
  catalog generator, and `development` (`DevelopmentCatalog`,
  `DevelopmentProvider`, `load_uri`).
- `hot-reload`: `request_reload` and `hot_reload_system`. `http`:
  `HttpProvider`. `lz4`, `zstd`: the matching decompressors.

## Testing

- `src/tests/`: one directory or file per module, with `src/tests/server/`
  covering async loads, concurrency, dependencies, groups and unloads.
- `tests/integration/main.rs`: `dlc` and `loader` with `authoring`,
  `eviction_contract` with `std`.
- `breadth.acacia-loader` runs the tests with `authoring`;
  `isolation.loader-no-default-lint` lints without default features.
- `formal.reachability.{loader-eviction,loader-eviction-allocations}` compile `benches/eviction.rs` and `benches/eviction_allocations.rs`.
- Feature-coverage rows check bare no-default and desktop powersets (`hot-reload`, `authoring`).

## Entry points

- `AssetLoaderPlugin`; `AssetServer::{add_catalog,add_provider,register_loader,loader_type_names,load,load_key}`; `Handle::{get,state}`; `AssetEvent`.
- `script`: opt-in script surface re-exporting `Bytes` and `Text`. `Handle` is engine API: scripts name assets by `AssetRef` and hold them by `AssetHandle`.
