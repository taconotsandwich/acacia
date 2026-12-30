# acacia-boot-linkcheck

Proves `acacia-boot` links and runs as a no_std host: a test script and
three firmware and shell binaries that its integration tests build and run.

Package: none. Zone: dev.

## Responsibilities

- Builds the no_std host shapes with a script linked in and checks the
  linked artifacts: the bare ELF, a QEMU boot, a desktop process. The
  linkcheck and desktop probe binaries mirror the hosts `acacia-build`
  generates (`crates/acacia-build/src/build/no_std_host/render.rs`).

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `Ticker` and `LinkcheckSettings` (`#[project_settings("linkcheck_settings")]`): counts updates, waits frames/seconds/end-of-frame and requests exit with `LinkcheckSettings::exit_code` (default `BEHAVIOR_EXIT_CODE`) |
| `src/bin/acacia-runtime-linkcheck.rs` (`bare`) | A `_start` that calls each `acacia_host_*` export, empty firmware hooks, a 256 KiB `ArenaAllocator` |
| `src/bin/acacia-runtime-qemu.rs` (`bare`) | Firmware for the QEMU aarch64 `virt` machine: boots the image the harness loads at a fixed address, ticks at most 600 frames, writes the hooks to the PL011 UART, exits through semihosting |
| `src/bin/acacia-runtime-desktop-probe.rs` (`desktop`) | A C `main` that calls `acacia_boot::shell_libc::run` |
| `build.rs`, `qemu/virt.ld` | Keeps the four host exports in the bare image under LTO; the QEMU image layout and stack |

## Key types

- `Ticker` and `BEHAVIOR_EXIT_CODE` (23): the script every run boots;
  that exit code proves it registered, attached, updated and resumed.

## Invariants and decisions

1. Each binary names the library with `extern crate`: nothing else
   references it, and the script records reach the image only through
   the link.
2. Bare links pass `-znostart-stop-gc` so the linker keeps
   `linkme_SCRIPT_RECORD_BUILDERS`; the tests fail on an empty section.
3. The QEMU firmware exits with the game's exit code, or 64 (init), 65
   (tick), 66 (shutdown) or 67 (tick limit).
4. Tests build the binaries with nested cargo builds behind a file lock
   (`lock_cargo`).
5. Without the `aarch64-unknown-none` target, `qemu-system-aarch64` or
   the LLVM tools, the bare and QEMU tests print a skip reason and
   return. With `ACACIA_REQUIRE_QEMU` set to 1, as
   `isolation.engine-no-std-qemu-boot` sets it, a missing QEMU or target
   fails instead.

## Dependencies

- `acacia-boot`, `acacia-script-rs` (`plugin`); `acacia-ffi-abi` on
  Windows MSVC. Tests: `acacia-file-lock`, `tempfile`, `wait-timeout`.
- Must not depend on `acacia-editor`, `acacia-editor-host` or
  `acacia-editor-app` (`dependency_contract`). No dependents.

## Features

- `std` (default): the hosted build, with `acacia-boot/test-fixtures`,
  whose content images the tests boot.
- `bare`: `acacia-boot/bare`; builds the linkcheck and QEMU binaries.
- `desktop`: `acacia-boot/desktop`; builds the desktop probe.

## Testing

- One binary, `tests/integration/main.rs`. `bare_link` builds the bare
  image for `aarch64-unknown-none` and checks with `llvm-readelf` and
  `llvm-nm` that it keeps a non-empty record section, defines the four
  `acacia_host_*` exports and has no undefined symbols. On macOS and
  Linux, `qemu_boot` boots a scripted and a corrupt image under QEMU and
  `desktop_probe` runs the probe on a scripted, a missing and a corrupt
  image.
- In `NAMED_STEP_PACKAGES`, so no breadth step.
  `isolation.engine-no-std-bare-linkcheck`,
  `isolation.engine-no-std-qemu-boot` (Linux) and
  `isolation.engine-no-std-desktop-probe` select a test module by name;
  renaming one breaks its step. `isolation.engine-no-std-aarch64-check`
  checks the crate for `aarch64-unknown-none`; the
  `formal.reachability.boot-linkcheck-*` steps (`bare`, `qemu`,
  `desktop`) compile each binary.

## Entry points

- The binaries `acacia-runtime-linkcheck`, `acacia-runtime-qemu` and
  `acacia-runtime-desktop-probe`, built by the tests and steps only.
