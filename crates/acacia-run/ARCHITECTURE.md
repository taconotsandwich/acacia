# acacia-run

The `acacia run` command: builds a project for one target through `acacia-build`, deploys the result to the host,
an Android device, an iOS Simulator or a local browser, and launches it. It also runs the instances of a Play
plan together on the host, and all but one beside a caller.

Package: none. Zone: tooling.

## Responsibilities

- Owns deploying and launching what `acacia-build` produced: the desktop player, the Android APK over `adb`, the
  iOS Simulator `.app` over `xcrun simctl`, the Web bundle on a localhost server, the dedicated server.
- Owns supervising a plan run, also one whose caller runs an instance itself: when each instance starts, its
  launch values, how its output looks and when the run ends. The plan format and its references belong to
  `acacia-project`.
- Owns the `--smoke-seconds` check (the app must still be alive when the time is up) and the `--inspect`
  plumbing for each target.
- Builds nothing itself: every run starts with `cmd_build_with_options` and
  finds its output through the `BuildPaths` it returns.
- Ends early once its caller sets the cancellation flag it was given; it
  installs no signal handler. No unsafe code (`#![forbid(unsafe_code)]`).

## Layout

| Module | Responsibility |
|---|---|
| `run` | `RunOptions`, `cmd_run` dispatch by `TargetPlatform`, `cmd_run_server`, `cmd_run_plan`, `RunInspectConfig`, `RunningProcess`, smoke duration validation, the cancellable builds and waits, `GameSource` (what the games of a plan are built from) |
| `plan` | `resolve_plan`, which refuses an instance this run cannot start; `headless_browser`, the executable for a plan with a headless page; `build_roles`, one build for each pair of role and target; `environment` and `page_query`, the launch values of a native and of a web instance |
| `plan::supervisor` | `supervise`: serves the pages, starts the instances, reads their output and consoles, judges their exits and ends them; it knows executables and a bundle, no builds |
| `plan::companions` | A plan without the instance its caller runs, and one game alone (`GameBuilds::build_instance`): resolves and builds it, and runs the supervisor's `accompany` on a thread |
| `folder` | `RunFolder`, `builds/runs/<process id>-<count>` of the project, taken at the first bundle under `builds/runs.lock` and kept by a `FileLock` on `<name>.lock` beside it: the games of a run on the host, and the Player images of an `acacia-test-runner` run, are bundled there, one folder `<role>-<package token>` per role and `TargetPlatform`, and start from it; it goes on drop, and a run removes the folder of each run whose lock is free |
| `desktop` | Finds the packaged executable in the build's bundle directory, spawns it from its own directory under `ProcessContainment`, polls until exit, the smoke deadline or cancellation |
| `android` | Assembles the debug APK with the emitted Gradle project's wrapper, picks a ready `adb` device, installs, launches the `NativeActivity`, checks liveness with `pidof` |
| `ios` | Builds the emitted Xcode project with `xcodebuild` for `iphonesimulator`, boots a simulator, installs and launches with `simctl` (macOS only) |
| `web` | Runs a `WebBundleServer` over the Web bundle until the smoke deadline or cancellation; `build_bundle`, which plan runs use too |
| `browser` | `open_page` starts the host's opener for an address; `launch_query` writes the launch values of a page as its query |
| `web_relay` | `WebInspectRelay`, the inspection relay for the browser player, as the server's `WebBundleRoutes` |
| `error` | `RunError`: build, manifest, I/O, target, player, plan, mobile tool, web server and web relay errors; `InstanceExit` |

## Key types

- `RunOptions`: the smoke duration, Web port, browser, inspect address and
  cancellation flag of a client run.
- `RunInspectConfig`: the `--inspect` listen address and an `InspectToken`,
  read from `ENV_INSPECT_TOKEN` or generated. Desktop and server players
  receive them as `ENV_INSPECT_LISTEN` and `ENV_INSPECT_TOKEN`, the iOS
  Simulator through `SIMCTL_CHILD_` variables, Android through `adb forward`
  and an `acacia_launch.txt` of launch values, which `acacia-runtime` reads.
- `RunningProcess`: a child with its `ProcessContainment`, ended on drop.
- `CompanionPlan`: a plan without one instance, which no other may refer to. `GameBuilds` makes each role once
  for every plan of a project, in a `RunFolder` it holds, and `CompanionLaunch` starts any number of sets of the
  games. Each launch and the supervisor thread of each start hold the folder.
- `Companions`: one such set. It tells the lines, each published value, the
  environment of the missing instance, an end that fails the run and, once
  `settle` asks for it, that every end so far was told.
- `PageOpener`: the program that opens a page, in its own process group. It is
  watched for a failure, never waited for or ended: it can be the browser.
- `InstanceLaunch`: a `ResolvedInstance` with its executable, or with the
  bundle directory of a web one.
- `WebInspectRelay`: relays frames between the newest browser player, at
  `/__acacia/inspect/player/<secret>`, and the newest admitted client, over TCP
  or `/__acacia/inspect/client`; a peer that leaves detaches only itself.

## Flow

`acacia-cli`'s run route calls `cmd_run`, or `cmd_run_server` for the server role. `cmd_run` resolves the
smoke duration and inspect config, rejects `--web-port` and `--no-open` off the Web target, and dispatches:
Android, iOS Simulator and Web by name, any target that `supports_server_build` to the desktop runner,
anything else is an error. Each runner builds with `RuntimeRole::Client`, locates its artifact, deploys and
launches. With a smoke duration it waits, checks the app is still alive and stops it. `cmd_run_server` runs
the bundled executable of a `RuntimeRole::Server` build to completion, as a `RunningProcess`. The cancellation
flag ends either with `RunError::Interrupted`.

`cmd_run_plan` resolves the plan, finds the browser of its headless pages, builds its roles with their
bundles in a `RunFolder` and supervises. One `WebBundleServer` on a free port, whose origin is
`{session:web.origin}`, starts first and serves every web instance. An instance starts once `launch_values`
finds every value it refers to: a native one as a process, a web one as a page in the default browser, or
with a headless view in a `HeadlessBrowser` of its own. One loop takes the lines that two threads read from
each process and those that the `PageConsole` holds for each page. It shows them as `[<instance>] <line>`
and keeps the published values. It also sees exits: an essential instance or the last one that can end ends
the plan, as does one that ended without a value another waits for. A plan of pages in windows alone runs
until it is cancelled.

## Invariants and decisions

1. A target runs only on a host that can execute it: desktop and server runs
   check `is_native_host` before building, and point at `acacia build`.
2. With a smoke duration (zero is refused) an app that exits before its end,
   even with success, and a plan's page that shows an error fail the run.
3. A player or server dies with the run: `RunningProcess` ends on drop and when the run is killed.
4. `acacia-web-bundle-server` decides what a request of a Web run gets;
   the relay takes only the upgrades of its two paths. The server stops
   before the relay does, so no upgrade reaches a relay that has shut down.
5. A cancelled server run's server gets `request_stop` and `SERVER_SHUTDOWN`
   to end by itself, and is then killed, as in 7. An app on a device or
   simulator is left running.
6. A plan's launch values travel only in the environment or in a page's
   address. Neither that nor a published value is shown: it can be a secret.
   A stack trace can name the address, so its query is cut from console lines.
7. However a plan run ends, its players with a window and headless browsers
   are terminated; its servers and headless players get `request_stop` and
   `SERVER_SHUTDOWN` first. On Windows `request_stop` sends nothing: only the
   console's Ctrl-C reaches them, and any other end kills them when that time
   is up. The server of the pages goes last; the default browser is left alone.
8. An exit counts once the output of the instance has ended, so a value it
   published last is not missed. A descendant that left the containment can
   hold that output open, so the wait ends after `OUTPUT_GRACE`; a page's
   console has no end, so there it always takes that long.
9. Nothing tells the run that a page in a window was closed: an instance that
   waits for a value of one waits until the run ends.
10. A player trusts every admitted client, so the loopback relay requires a
    constant-time secret: the relay's in the player path, the token in an
    opening `ClientHello` for a client (else `AuthRejected`). Players get
    that hello first; WebSockets poll via `SingleReadStream` and `MAX_` caps.
11. A game of a plan run, of `GameBuilds`, or of a desktop, Web or server run starts from the bundle in its run's
    `RunFolder`, which no other build replaces, and none of them writes the product's own `bundle`. Runs differ
    only in `BuildOptions::bundle_dir`: the builds of a product share its staging and caches, one at a time, so an
    unchanged later build compiles nothing again. A killed run's games end with it (3), its folder with the next
    run of the project. Only a free lock tells that a run ended, never a process id: runs in other process
    namespaces share the folder. Android and iOS runs install from the product's `bundle`.

## Dependencies

- `acacia-app` (`LaunchKey`, `PublishedValue`, no feature of it), `acacia-asset` (`RuntimeRole`), `acacia-build`
  (builds, `BuildContext`, `TargetPlatform`), `acacia-project` (`ProjectManifest`, `play_plan`), `acacia-inspection`
  (`remote`), `acacia-paths` (`share_directory`, `project_builds_dir`), `acacia-process-supervisor`
  (`ProcessContainment`), `acacia-file-lock` (`FileLock`, the lock of a run's folder), `acacia-web-bundle-server`
  (Web server, page console, headless browser), `acacia-fs` (`find_executable`).
- Dependents: `acacia-cli` (feature `run`), `acacia-test-runner` (`build`: `GameBuilds`, `RunFolder`).

## Features

- One feature per engine package, each forwarding to the same feature of
  `acacia-build`, all on by default. `just packages sync --write` generates
  them from the package catalog; `acacia-cli` forwards its own to them.

## Testing

- `src/tests/`: `run` covers smoke validation, host checks, the bundle names of a `RunFolder` and the `simctl`
  parser, its `server.rs` a server run asking its server to stop; `desktop.rs` runs shell-script players to their
  exit, the smoke deadline and cancellation; `plan` covers what a plan needs before it starts and the folder of
  each run, its `supervisor.rs` plans of shell scripts, `companions.rs` those without one instance and two runs in
  one project folder whose builds stand in for `acacia-build`, `pages.rs` headless pages and consoles; `run/web`
  serving, the port and a relay round trip; `run/web_relay.rs` who is admitted and gets frames; `run/browser.rs`
  the opener and the query. A script stands in for a browser.
- Steps: `breadth.acacia-run`.

## Entry points

- `cmd_run`, `cmd_run_server`, `cmd_run_plan`; `CompanionPlan::resolve`; `RunFolder::new`.
