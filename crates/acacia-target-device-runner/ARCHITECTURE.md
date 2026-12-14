# acacia-target-device-runner

Installs, launches, and observes exported Acacia Android APKs and iOS
Simulator app bundles on a leased device or simulator, polling device logs
for boot and render readiness and cleaning up installed apps on exit.

Package: none. Zone: dev.

## Responsibilities

- Reserves the target device with an exclusive lock file matching
  `acacia-test-runner`'s lease directory so concurrent mobile runs do not
  collide on one emulator or simulator.
- Installs an exported Android `.apk` through `adb`, launches its
  activity, polls `logcat` and `pidof` until expected startup and render
  logs appear or a crash/timeout occurs, and force-stops and uninstalls
  the package cleanly on exit.
- Boots (if shut down) and leases an iOS Simulator through `xcrun
  simctl`, installs an `.app` bundle, launches it with `SIMCTL_CHILD_RUST_LOG`
  captured to files and `log show`, verifies expected startup and
  rendered frame logs, and terminates and uninstalls cleanly on exit.

## Layout

| Module | Responsibility |
|---|---|
| `src/main.rs` | Top-level dispatch and exit-code mapping (`0` success, `1` device/observation failure, `2` usage) |
| `cli` | `Command`, `AndroidOptions`, `IosSimOptions`, argument parsing and path/identifier checks |
| `device` | Device selection, lease locking, contained subprocess execution, deadline polling, log matching |
| `android` | `adb` install, `am start -W`, `logcat`/`pidof` polling, failure detection, RAII cleanup |
| `ios` | `xcrun simctl` boot/install/launch, stdout/stderr and OSLog polling, failure detection, RAII cleanup |

## Key types

- `Command` (`AndroidOptions` | `IosSimOptions`): validated CLI options
  including package/bundle identifiers, optional `--device`, deadline
  timeout, `--log-out`, and `--expect-log` substrings.
- `RunnerError`: separates `Usage` (exit 2) from `Failed` (exit 1).
- `AndroidSession` / `IosSimSession`: Drop guards ensuring force-stop or
  terminate and uninstall run on every exit path.

## Flow

1. `cli::parse_args` validates the subcommand (`android` or `ios-sim`),
   artifact path, identifier, and options before touching any device.
2. `device::resolve_device_id` picks `--device`, then
   `ACACIA_ACCEPTANCE_ANDROID_DEVICE_ID` /
   `ACACIA_ACCEPTANCE_IOS_DEVICE_ID`, then single online device discovery.
3. `device::acquire_device_lease` locks `/tmp/acacia-test-device-leases`.
4. `android::run` / `ios::run` install, launch, poll logs until all
   expected markers appear without fatal or surface/render errors, write
   `--log-out` if requested, and run session cleanup before releasing the
   device lease.

## Invariants and decisions

1. Exit status `2` means CLI misuse or invalid local inputs; exit status
   `1` means a device, launch, crash, timeout, or cleanup error.
2. Subprocesses and lock waits execute through
   `acacia-process-supervisor` against bounded deadlines without sleeping
   to mask readiness races.
3. Every Drop path attempts app termination and uninstallation while the
   exclusive device lease is held.

## Dependencies

- `acacia-process-supervisor` (process containment, bounded waiting, file
  locks), `serde_json` (`simctl list --json` parsing). Dev: `tempfile`.
- Dependents: none at compile time. `acacia-dev-fixtures` builds it and
  `acacia-cli` export tests invoke `ACACIA_TARGET_DEVICE_RUNNER_PATH`.

## Testing

- Unit tests in `src/tests/` (`cli`, `device`, `android`, `ios`) cover
  argument parsing, device selection, JSON parsing, and failure detection.
- Integration tests in `tests/integration/main.rs` cover CLI misuse and
  end-to-end Android and iOS Simulator workflows against fake `adb` and
  `xcrun` scripts on Unix hosts.
- Steps: `breadth.acacia-target-device-runner`; `android.cli-export-device`
  and `ios.cli-export` build it through `export.fixture-target-device-runner`.

## Entry points

- The `acacia-target-device-runner` binary (`android` and `ios-sim`).
