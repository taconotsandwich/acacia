# acacia-run

The `acacia run` command: builds a project for one target through
`acacia-build`, deploys the result to the host, an Android device, an iOS
Simulator or a local browser, and launches it.

Package: none. Zone: tooling.

## Responsibilities

- Owns deploying and launching what `acacia-build` produced: the packaged
  desktop player, the Android APK over `adb`, the iOS Simulator `.app`
  over `xcrun simctl`, the Web bundle on a localhost server, and the
  dedicated server executable.
- Owns the `--smoke-seconds` check (the app must still be alive when the
  time is up) and the `--inspect` plumbing for each target.
- Builds nothing itself: every run starts with `cmd_build_with_options` and
  finds its output through the `BuildPaths` it returns, never by rebuilding
  a path.
- Ends early once its caller sets the cancellation flag it was given; it
  installs no signal handler of its own.
- Holds no unsafe code (`#![forbid(unsafe_code)]`).

## Layout

| Module | Responsibility |
|---|---|
| `run` | `RunOptions`, `cmd_run` dispatch by `TargetPlatform`, `cmd_run_server`, `RunInspectConfig`, smoke duration validation, the cancellable build and waits |
| `desktop` | Finds the packaged executable in the build's bundle directory, spawns it from its own directory under `ProcessContainment`, polls until exit, the smoke deadline or cancellation |
| `android` | Assembles the debug APK with the emitted Gradle project's wrapper, picks a ready `adb` device, installs, launches the `NativeActivity`, checks liveness with `pidof` |
| `ios` | Builds the emitted Xcode project with `xcodebuild` for `iphonesimulator`, boots a simulator, installs and launches with `simctl` (macOS only) |
| `web` | Runs a `WebBundleServer` over the Web bundle until the smoke deadline or cancellation, opens the default browser |
| `web_relay` | `WebInspectRelay`, the inspection relay for the browser player, as the server's `WebBundleRoutes` |
| `error` | `RunError`: build, manifest, I/O, target, player, mobile tool, web server and web relay errors |

## Key types

- `RunOptions`: the smoke duration, Web port, browser, inspect address and
  cancellation flag of a client run.
- `RunInspectConfig`: the `--inspect` listen address from
  `parse_inspect_arg` and an `InspectToken`, read from
  `ENV_INSPECT_TOKEN` or generated. Desktop and server players receive
  them as `ENV_INSPECT_LISTEN` and `ENV_INSPECT_TOKEN`; the iOS Simulator
  through `SIMCTL_CHILD_` variables; Android through `adb forward` and an
  `acacia_launch.txt` file of launch values written with `run-as`, which
  `acacia-runtime` reads at start.
- `WebInspectRelay`: bridges the browser player's WebSocket at
  `/__acacia/inspect/player` and native `RemoteInspectionClient` peers,
  over raw TCP on the inspect address or WebSocket at
  `/__acacia/inspect/client`. It forwards frames without reading them.
  The page's address sets the player's launch values `inspect.connect` and
  `inspect.token`, and the handshake runs end to end. Frames for a player
  not connected wait in a queue of at most `MAX_PENDING_FRAMES`.

## Flow

`acacia-cli`'s run route calls `cmd_run`, or `cmd_run_server` for the
server role. `cmd_run` resolves the smoke duration and inspect
config, rejects `--web-port` and `--no-open` off the Web target, and
dispatches: Android, iOS Simulator and Web by name, any target that
`supports_server_build` to the desktop runner, anything else is an error.
Each runner builds with `RuntimeRole::Client`, locates its artifact,
deploys and launches. With a smoke duration it waits, checks the app is
still alive and stops it; Android and iOS print the device log tail, and
the Web server simply stops serving. `cmd_run_server` builds with
`RuntimeRole::Server` and runs the returned `BuildPaths`'
`linked_executable` to completion. The cancellation flag stops the build,
then the launched product, and the run ends with `RunError::Interrupted`.

## Invariants and decisions

1. A target runs only on a host that can execute it: desktop and server
   runs check `is_native_host` before building, so a cross target fails
   fast and points at `acacia build`.
2. With a smoke duration, an app that exits before the deadline fails the
   run even with a success status; a smoke duration of zero is refused.
3. A desktop player always dies with the run: `RunningPlayer` terminates
   its `ProcessContainment` and kills the child on drop.
4. `acacia-web-bundle-server` decides what a request of a Web run gets;
   the relay takes only the upgrades of its two paths. The server stops
   before the relay does, so no upgrade reaches a relay that has shut down.
5. A cancelled server gets `SERVER_SHUTDOWN` to end by itself, since a
   terminal's Ctrl-C reaches it too, and is then killed. An app launched on a
   device or simulator is left running.

## Dependencies

- `acacia-asset` (`RuntimeRole`), `acacia-build` (builds,
  `BuildContext`, `TargetPlatform`, `resolve_android_sdk`,
  `sanitize_identifier`), `acacia-project` (`ProjectManifest`),
  `acacia-inspection` (`remote` wire format, tokens),
  `acacia-process-supervisor` (`ProcessContainment`),
  `acacia-web-bundle-server` (the Web server and its routes), `acacia-fs`
  (`find_executable` for `adb`, `xcrun`, `xcodebuild`).
- Dependent: `acacia-cli`, behind its `run` feature.

## Features

- One feature per engine package, each forwarding to the same feature of
  `acacia-build`, all on by default. `just packages sync --write`
  generates them from `crates/acacia-engine-packages/catalog/packages.toml`;
  `acacia-cli` forwards its own package features to them.

## Testing

- `src/tests/`: `run` covers smoke validation, server host checks and the
  `simctl` device parser; `src/tests/desktop.rs` runs shell-script players
  for exit propagation, the smoke deadline and cancellation; `src/tests/run/web`
  covers serving until cancelled, the port, browser launch commands, the
  upgrades the relay takes, and a relay round trip between a fake player
  and TCP and WebSocket clients.
- Steps: `breadth.acacia-run`.

## Entry points

- `cmd_run` and `cmd_run_server`, called by `acacia-cli`'s run route.
