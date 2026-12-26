# acacia-net-editor

The editor side of the networking package: the plans Play starts a
networked game with, so a project tries its game as a server and clients
without writing a plan of its own, and the "Network" window, which shows
the session of each running game and changes the link it simulates.

Package: `acacia-networking`. Zone: tooling.

## Responsibilities

- Registers three `PlayPreset`s in the editor registry. Each makes a
  `PlayPlan` from the numbers of servers, clients and bots the user sets.
- Gives every game the launch values that make it listen or connect.
  Starting the games, filling the references and keeping the numbers is
  the job of `acacia-editor`.
- Declares the "Network" window. What it shows comes from the inspection
  provider of `acacia-net` in each game, through the editor's routes.

## Layout

| Module | Responsibility |
|---|---|
| crate root (`src/lib.rs`) | `PACKAGE`, `PLUGIN_NAME` and `register`, which adds nothing without `host` |
| `play_plans` (`host` only) | The three presets, their limits and the games they start |
| `network` (`shell` only) | The window. `games` asks the routes, `rates` makes bytes per second of two captures, `counters` lists what a capture counted, `link` holds the fields and the common links, `model` joins them into a view, `window` writes the view to the document |
| `build.rs`, `editor-assets/network.html` | Under `shell`, compiles the window's document as an editor asset of `acacia-networking` |

## Key types

- None that is public. It fills `PlayPreset` of `acacia-editor` and
  builds `PlayPlan` and `InstanceSpec` of `acacia-project`.
- `NetworkModel` holds the last capture of each game and what a person
  typed. Its `NetworkView` is all the window shows.

## Flow

| Plan | Games | Numbers, as default and limit |
|---|---|---|
| "Server + clients" | one dedicated `server`, each `client` in a window, each `bot` without one | clients 1 and 16, bots 0 and 32 |
| "Host + clients" | one `host`, a client in a window that also listens, and each `client` in a window | clients 1 and 16 |
| "Servers + clients" | each dedicated `server`, and each `client` in a window | servers 2 and 8, clients 2 and 16 |

1. A game that listens gets `net.listen` with a free port of loopback and
   `net.quic.identity` `dev`.
2. It publishes `net.bound.quic` and `net.quic.pin` once it listens.
3. A game that connects refers to both in `net.connect` and
   `net.quic.trust`, so Play starts it after its server.

While it is visible, the window does this twice a second:

1. If the games can have changed, it asks the mode of Play and, unless
   that is Edit, the session's snapshot for the games and their states.
2. It captures `acacia.net` in every game that runs, by the `instance`
   argument of the Play inspection routes.
3. It writes the view to the document when it differs from the last one.

A changed link goes out as a `NetInspectionCommand` to the chosen game or
to each that has a session. A game answers with a new record, which takes
the place of its last one, or with a refusal, shown beside the field whose
launch key it names.

## Invariants and decisions

1. Every game that listens is essential, and no other is: its end ends
   Play, while a client can leave and the rest play on.
2. "Servers + clients" deals the clients out over the servers in turn.
   Each client is an instance of its own, named as a count names it.
3. "Servers + clients" with no server is refused. With no client, a plan
   starts only the games that listen.
4. The launch keys are the ones `NetworkServerOptions::from_launch` and
   `NetworkClientOptions::from_launch` of `acacia-net` read. The plans do
   not depend on `acacia-net`; only the window does, for the format of its
   inspection.
5. Play offers the plans only in projects that enable the package, a rule
   `acacia-editor` keeps for every preset.
6. The game judges a link's limits, and the window shows its words. The
   window refuses only text that is no number.
7. A rate needs two captures of one Play session whose counters did not
   go back, so a game that starts again has none until its second capture.
8. `counters` names every field of the counter records, so a new one does
   not compile until it is listed.
9. The session's snapshot is the whole project, so the window asks for it
   only after Play started, paused or ended, while a game starts or stops,
   and when a game gave no answer. It keeps the Play session of each game,
   so a game that runs is asked one route for each capture.

## Dependencies

- `acacia-editor-protocol`; with `host`, `acacia-editor`, `acacia-project`
  and `acacia-asset` (`RuntimeRole`).
- With `shell`, `acacia-editor-rs`, `acacia-script-rs` and
  `acacia-ui-api` for the window, `acacia-net` without its default features
  for the inspection records, and `acacia-editor-build` in the build script.
- Dependents: `acacia-editor-app` and `acacia-editor-cli`, each through
  its `editor-package-acacia-networking` feature. A choice of a plan is
  stored for the project, so both editors have to know the plans.

## Features

- `host`: the presets. Turned on by both dependents.
- `shell`: the window, on top of `host`. Turned on by
  `acacia-editor-app`; the command line has no windows.

## Testing

- `tests/integration/play_plans.rs` resolves each preset for its least,
  default and greatest numbers, and checks the launch values of every
  game, the server of every client, and that Play offers the plans only
  with the package.
- `tests/integration/linkage.rs` checks the catalog entry, which hosts
  link the crate and that only `acacia-editor-app` turns `shell` on.
- `tests/integration/window.rs` (`shell`) checks that a linked editor
  declares the window with the package and not without it.
- `tests/integration/live_play.rs` (Unix) plays "Server + clients" and
  "Host + clients" in real children: C# games built for both roles connect
  to each other with the published pin and replicate a value. Its project
  helpers are `acacia-editor`'s `test_play_project`.
- `src/tests/network/` runs the model over routes that answer what a test
  gives them (`play.rs`) and over a real session (`provider.rs`), and the
  window in a linked editor session against its compiled document.
- Steps: `breadth.acacia-net-editor`, run with `host` and `shell` on, and
  `editor.networking-live-play`.

## Entry points

- `register`, called from `crates/acacia-editor-app/src/package_editors.rs`
  and `crates/acacia-editor-cli/src/package_editors.rs`.
