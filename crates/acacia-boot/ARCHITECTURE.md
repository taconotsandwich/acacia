# acacia-boot

The no_std game host: boots a content image into an `App` with the game's
Rust scripts linked in, ticks it and shuts it down, behind a C ABI for
bare-metal firmware and a libc process shell for desktops.

Package: none. Zone: runtime.

## Responsibilities

- Owns the host lifecycle (`Host`): decode the content image, apply its
  scoped settings, register the linked `#[script]` and `#[data]` types,
  load the startup node, then tick and shut down.
- Owns the two no_std entry shapes: the `acacia_host_*` C ABI of `ffi`
  (`bare`), declared in `include/acacia_host.h`, and the libc shell of
  `shell_libc` (`desktop`, macOS and Linux).
- Owns `ArenaAllocator`, a firmware host's global allocator, and the
  panic handler and unwinder shims of each no_std link.
- Runs nodes, settings and Rust scripts only; `acacia-build` refuses
  other engine packages for a no-std host (`no_std_host_cargo_features`).

## Layout

| Module | Responsibility |
|---|---|
| `host` | `Host`, `TickStatus`, `run_ticks`, `run_headless_once`; `BOOT_LOCK` serializes boots |
| `image` | `decode_boot_content` into `BootContent`; `scoped_setting_identity` maps a settings path to its `SettingsScope` (project or player) and key |
| `scripts` | `wire_scripts`, `route_pending_scripts` and its frame-end pass (`install_pending_script_attach_pass`), `AttachFailures`, the registry handles |
| `world` | `load_startup_node`: reads a binary node file into the world and records it in `LoadedNodeRegistry` |
| `error` | `BootError`, `TickError`, `RunError` |
| `ffi` (`bare`) | The four `acacia_host_*` exports over one static `Host`; `src/ffi/hooks.rs` calls the firmware's `acacia_host_on_panic` and `acacia_host_log` |
| `shell_libc` (`desktop`) | `run`: `parse_args`, `locate_content_image`, `seed_from_env_or_clock`; `LibcAllocator`, `panic_abort` |
| `alloc_arena` | `ArenaAllocator<N>`: `talc` over an inline byte array behind a spin lock |
| `test_fixtures` (`test-fixtures`) | Content images, manifests and node files for this crate's and `acacia-boot-linkcheck`'s tests |

## Key types

- `Host`: one booted `App` and its exit code. `Host::boot` takes the image
  bytes and a 16-byte seed; `tick` advances `Time` by a delta and runs one
  frame; `shutdown` consumes it.
- `BootContent`: what boot reads from a `ContentImage`: the
  `RuntimeManifest`, each settings table with its scope, and the startup
  node's path and bytes, borrowed from the image.
- `AttachFailures`: script attachment failures, deduplicated; `tick`
  drains them into `TickError::AttachFailures`.
- `NativeScriptRegistryHandle` and `NativeDataRegistryHandle`: the wired
  registries, read by `native_script_registry` and `native_data_registry`.

## Flow

`Host::boot` takes `BOOT_LOCK`, sets the fresh id seed
(`acacia_core::set_fresh_id_seed`), decodes the image and reports the
engine identity, warning when the content came from another engine build.
It builds an `App` with `DefaultPlugins` and `NodePlugin`, installs the
splines (`acacia_spline::engine::install_splines`), loads the scoped
settings tables, runs `wire_scripts`, loads the startup node, attaches the
scripts its entities name (`route_pending_scripts`) and installs the
frame-end pass that attaches scripts spawned later. Each `tick` advances
`Time`, runs `App::run_once`, drains `AttachFailures` and reads `AppExit`.

`wire_scripts` reads the records of this binary's own link
(`register_linked_native`), resolves script access against a fixed list
(`AppExit`, `Time`, `EngineEvent`, plus audio with
`acacia-audio`) and installs script time and the lifecycle systems.

## Invariants and decisions

1. The host and its game scripts are one cargo graph, so registration
   reads the record slices of its own binary: no ABI seam, no manifest
   pointer, all or nothing. A link keeps those sections with
   `-znostart-stop-gc`, as `include/acacia_host.h` states. With no linked
   scripts only the data registry handle is installed.
2. Boot fails on any settings, script wiring or startup node error. An
   authored script nothing registers is an attach failure, so the first
   `tick` returns an error instead of running without it.
3. After an exit request `tick` returns `TickStatus::Exit` once, then
   `TickError::Exited`. The C ABI returns 1 for the exit and
   `ACACIA_HOST_ERR_TICK` after it.
4. The C ABI holds one host behind a spin mutex. A second
   `acacia_host_init` returns `ACACIA_HOST_ERR_ALREADY_INIT`; a null or
   empty content range, or one longer than `isize::MAX`, returns
   `ACACIA_HOST_ERR_NULL`; a null seed boots with zeros. Errors reach
   `acacia_host_log` at level 3, cut to 256 bytes; a panic reaches
   `acacia_host_on_panic`, then spins.
5. `include/acacia_host.h` declares every export, hook and error code of
   `ffi`; `acacia-build` stages it with a bare host.
6. `rust_eh_personality` is defined only by a no_std `bare` or `desktop`
   link, which has no libstd to supply it; a std link keeps libstd's. A
   Linux gnu desktop link names `gcc_s` for `_Unwind_Resume`.
7. `ArenaAllocator` claims its storage again whenever no allocation is
   live, since an empty arena may sit at another address. Firmware must
   not allocate from an interrupt that can preempt the lock holder.
8. The application signal system owns its `ApplicationSignalCursor`, so
   `OnApplicationQuit` fires once however often exit is requested.

## Dependencies

- `acacia-app`, `acacia-ecs`, `acacia-core`, `acacia-node`,
  `acacia-loader` (content image), `acacia-binary`, `acacia-events`,
  `acacia-engine-identity`, `acacia-ffi-abi`, `acacia-spline`; for scripts
  `acacia-script-host` (`plugin`), `acacia-scripting-core`,
  `acacia-script-fields`, `acacia-script-time`; `acacia-audio` with its feature.
  External: `talc`, `spin`, `thiserror`, `tracing`; `libc` with `desktop`.
- Must not depend on `acacia-editor`, `acacia-editor-host` or
  `acacia-editor-app` (`dependency_contract`).
- Dependents: `acacia-boot-linkcheck`, and the `acacia-runtime-host`
  crate `acacia-build` generates for a no-std host profile
  (`crates/acacia-build/src/build/no_std_host/render.rs`).

## Features

- `std` (default): the hosted build. Without it the crate is `no_std`
  with `alloc`, kept so by the `std_instead_of_core` family of lints.
- `bare`: `ffi`; in a no_std link, the panic handler over
  `acacia_host_on_panic`.
- `desktop`: `shell_libc` on macOS and Linux; in a no_std link,
  `LibcAllocator` as global allocator and `panic_abort`.
- `dimension-2d`, `dimension-3d`: forwarded to the app, node and script
  crates. `tracing-max-off`: tracing's `release_max_level_off`.
- `acacia-audio`: audio resources and the audio notice events for scripts.
  `test-fixtures`: `test_fixtures`, on through `acacia-boot-linkcheck`.
- `acacia-build` turns on `tracing-max-off`, `bare` or `desktop`, and the
  dimension features of the project's packages.

## Testing

- Unit tests in `src/tests/`, a module per source module;
  `src/tests/fixtures.rs` links a `#[script]` counter, so the unit binary
  boots real scripts. `ffi` and `shell_libc` tests need their features.
- `tests/integration/main.rs` checks a host that links no scripts, which
  the unit binary cannot; `tests/integration/host_callbacks.rs` (`bare`)
  defines the firmware hooks and checks a bad image reaches
  `acacia_host_log`.
- Steps: `breadth.acacia-boot`, `breadth.acacia-boot.bare`,
  `breadth.acacia-boot.desktop`, `isolation.engine-no-std-aarch64-check`
  (`bare` on `aarch64-unknown-none`). `acacia-boot-linkcheck` builds and
  runs the no_std links.

## Entry points

- `Host::boot`, `run_ticks` and `run_headless_once` for Rust callers.
- C ABI (`bare`): `acacia_host_init`, `acacia_host_tick`,
  `acacia_host_shutdown`, `acacia_host_exit_code`; the firmware supplies
  `acacia_host_on_panic` and `acacia_host_log`.
- `shell_libc::run` (`desktop`), the C `main` of a generated desktop
  host: `--ticks`, `--delta-ns`, `--data-dir`, `--seed`. It finds
  `content.image` through the flag, `ACACIA_DATA_DIR`, a data folder
  beside the executable or in the app bundle, then the working directory;
  it exits 64, 66 or 70 on bad arguments, a missing image or a host error.
- `ArenaAllocator`, a bare host's `#[global_allocator]`.
