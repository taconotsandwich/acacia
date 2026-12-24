# acacia-net-editor

The editor side of the networking package: the plans Play starts a
networked game with, so a project tries its game as a server and clients
without writing a plan of its own.

Package: `acacia-networking`. Zone: tooling.

## Responsibilities

- Registers three `PlayPreset`s in the editor registry. Each makes a
  `PlayPlan` from the numbers of servers, clients and bots the user sets.
- Gives every game the launch values that make it listen or connect.
  Starting the games, filling the references and keeping the numbers is
  the job of `acacia-editor`.

## Layout

| Module | Responsibility |
|---|---|
| crate root (`src/lib.rs`) | `PACKAGE`, `PLUGIN_NAME` and `register`, which adds nothing without `host` |
| `play_plans` (`host` only) | The three presets, their limits and the games they start |

## Key types

- None of its own. It fills `PlayPreset` of `acacia-editor` and builds
  `PlayPlan` and `InstanceSpec` of `acacia-project`.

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

## Invariants and decisions

1. Every game that listens is essential, and no other is: its end ends
   Play, while a client can leave and the rest play on.
2. "Servers + clients" deals the clients out over the servers in turn.
   Each client is an instance of its own, named as a count names it.
3. "Servers + clients" with no server is refused. With no client, a plan
   starts only the games that listen.
4. The launch keys are the ones `NetworkServerOptions::from_launch` and
   `NetworkClientOptions::from_launch` of `acacia-net` read. The crate
   does not depend on `acacia-net`.
5. Play offers the plans only in projects that enable the package, a rule
   `acacia-editor` keeps for every preset.

## Dependencies

- `acacia-editor-protocol`; with `host`, `acacia-editor`, `acacia-project`
  and `acacia-asset` (`RuntimeRole`).
- Dependents: `acacia-editor-app` and `acacia-editor-cli`, each through
  its `editor-package-acacia-networking` feature. A choice of a plan is
  stored for the project, so both editors have to know the plans.

## Features

- `host`: the presets. Turned on by both dependents.

## Testing

- `tests/integration/play_plans.rs` resolves each preset for its least,
  default and greatest numbers, and checks the launch values of every
  game, the server of every client, and that Play offers the plans only
  with the package.
- `tests/integration/linkage.rs` checks the catalog entry and which hosts
  link the crate.
- `tests/integration/live_play.rs` (Unix) plays "Server + clients" and
  "Host + clients" in real children: C# games built for both roles connect
  to each other with the published pin and replicate a value. Its project
  helpers are `acacia-editor`'s `test_play_project`.
- Steps: `breadth.acacia-net-editor`, run with `host` on, and
  `editor.networking-live-play`.

## Entry points

- `register`, called from `crates/acacia-editor-app/src/package_editors.rs`
  and `crates/acacia-editor-cli/src/package_editors.rs`.
