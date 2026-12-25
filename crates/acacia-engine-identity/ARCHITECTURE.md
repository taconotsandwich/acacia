# acacia-engine-identity

Records which engine build produced a binary or a project: the engine
version, the source commit and whether the source tree was dirty. The
build script stamps it into every build; tooling captures it from the
engine source and the runtime reports it.

Package: `acacia-core`. Zone: runtime.

## Responsibilities

- Owns `EngineBuildIdentity` and the constants `ENGINE_VERSION`,
  `ENGINE_DESCRIPTION`, `ENGINE_IDENTITY_ENV` and `ENGINE_IDENTITY_FILE`.
- Embeds the identity of this build (`compiled`) and reports it at
  runtime against the identity of loaded content (`report_runtime`).
- With `capture`: reads the identity from an engine checkout or an
  exported source stamp, passes it to child builds and checks that it did
  not change during a build; points child `cargo` runs at the engine's
  Rust toolchain, the operating system's libraries and the install's nasm.
- The runtime path is `no_std` with `alloc` and depends on no workspace
  crate.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | The constants, `compiled`, `report_runtime` |
| `identity` | `EngineBuildIdentity`, `EngineIdentityError`: validation, serde, `Display` |
| `capture` (`capture`) | `CaptureError`, `from_source`, `from_source_with`, `rerun_inputs`, `read`, `write`, `configure`, `require_unchanged` |
| `toolchain` (`capture`) | `ToolchainError`; `pin`, which sets `RUSTUP_TOOLCHAIN` from the engine's `rust-toolchain.toml`; `link_system_libraries`; `use_shipped_nasm`; `configure`, all three for a `cargo` command that compiles engine crates; `path_with_cargo` |
| `build.rs` | Compiles `identity` and `capture` itself and emits the `ACACIA_ENGINE_*` variables |

## Key types

- `EngineBuildIdentity`: version, commit and dirty flag. `new` refuses an
  empty or multi-line version and any commit that is not a full lowercase
  Git object id (40 or 64 hex digits); deserializing goes through `new`
  and denies unknown fields. `Display` shows the version, a 12-digit
  commit and a dirty marker.

## Flow

1. `build.rs` takes the identity from `ACACIA_ENGINE_IDENTITY` when a
   parent build supplies it, else captures it from the engine root with
   `from_source`, watching only the paths `rerun_inputs` names. It emits
   the version, commit, description and dirty flag as compile-time
   variables, which `compiled` reads.
2. `from_source` reads the commit and `git status` of a checkout (the
   version comes from this crate's `Cargo.toml`); a tree without `.git`
   reads the stamp in `engine-build.json` instead.
3. Tooling captures with `from_source`. `acacia-build` and
   `acacia-project` hand the identity to child builds with
   `capture::configure`; `acacia-dev-packages` stamps exported sources
   with `capture::write`; `acacia-build` and `acacia-dev-bundle` call
   `require_unchanged` after compiling, refusing a tree that changed.
4. `acacia-boot` and `acacia-runtime` call `report_runtime` with the
   content's identity: it logs the binary's identity through `tracing`
   and warns when the content came from another build.

## Invariants and decisions

1. `compiled` never consults the installation directory, the project or
   Git; the identity is fixed when the crate compiles.
2. Source capture must run at the root of the engine's own checkout and
   clears `GIT_DIR`, `GIT_WORK_TREE`, `GIT_INDEX_FILE` and
   `GIT_COMMON_DIR`, so a caller's environment cannot substitute a game
   repository. Untracked files do not make a tree dirty, and capture
   leaves the index untouched (it sets `GIT_OPTIONAL_LOCKS` to 0).
3. `rerun_inputs` returns only existing paths (HEAD, the index, HEAD's
   reflog, packed refs and the branch ref), since Cargo reruns a build
   script every time while a watched path is missing. No wall-clock value
   enters the stamp.
4. `capture` and `toolchain` exist only with the `capture` feature, so
   runtime builds never compile them or their `acacia-paths`, `serde_json`
   and `toml` dependencies.
5. A game build needs no development packages of the operating system.
   `alsa-sys` and `libudev-sys` ask `pkg-config` for theirs in a build
   script; on a Linux host `link_system_libraries` gives cargo that
   script's answer for the host's own target (`target.<triple>.<links>`):
   the library's file name, `libasound.so.2` or `libudev.so.1`, which every
   Linux desktop has. A new engine crate that links a system library this
   way gets a row in `LINUX_SYSTEM_LIBRARIES`. Cross builds keep the build
   scripts.
6. A game with video needs no nasm on `PATH`. The build script of the AV1
   decoder runs the program `NASM` names, and `use_shipped_nasm` names the
   one the running tool's install carries (`Bundle::nasm_dir`). A `NASM` of
   the caller or the command wins, and tools outside an install change
   nothing.

## Dependencies

- No workspace crate, but `acacia-paths` with `capture`. External: `serde`, `thiserror` and `tracing`
  without `std`, except that `capture` turns it on in `thiserror`;
  `serde_json` and `toml` with `capture` and in `build.rs`.
- Runtime dependents: `acacia-boot`, `acacia-runtime`, `acacia-loader`.
  Tooling: `acacia-cli`, `acacia-editor`, `acacia-editor-runtime`,
  `acacia-launcher` and `acacia-launcher-ui`; with
  `capture`, `acacia-build`, `acacia-project`, `acacia-test-runner`,
  `acacia-dev-bundle`, `acacia-dev-packages` and `acacia-dev-check`.

## Features

- `capture`: compiles `capture` and `toolchain`. Turned on by the build,
  project and dev tools listed above; the feature-coverage matrix in
  `acacia-dev-catalog` treats it as unsupported on Windows.

## Testing

- `src/tests/`: identity validation, serde and the installed-artifact
  case in `mod.rs`; `capture` builds temporary Git repositories and
  worktrees; `toolchain` covers the toolchain pin, the system library
  settings, the shipped nasm and `PATH` repair;
  `diagnostics` checks the `report_runtime` log lines.
- `breadth.acacia-engine-identity` runs with `--features capture`.

## Entry points

- `compiled` and `report_runtime` for the runtime.
- `capture::from_source`, `capture::configure`, `capture::write`,
  `capture::require_unchanged` and `toolchain::configure` for build
  tooling; `toolchain::link_system_libraries` and
  `toolchain::use_shipped_nasm` for a `cargo` run that keeps the project's
  own toolchain, the Cargo tests of `acacia-test-runner`.
