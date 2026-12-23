//! The plans Play starts a networked game with.
//!
//! A game reads its launch values with `NetworkServerOptions::from_launch` and
//! `NetworkClientOptions::from_launch`. A server listens on loopback, on a
//! free port and with a certificate made for that start, and publishes both.
//! Each client is given what its server published, so it starts after it.

use std::error::Error;
use std::path::Path;

use acacia_asset::RuntimeRole;
use acacia_editor::package::{PlayPreset, PresetCount, PresetCounts};
use acacia_project::play_plan::{InstanceSpec, InstanceTarget, InstanceView, PlayPlan};

use crate::PACKAGE;

/// Every server simulates a world of its own, so this protects the processor
/// time each one needs to keep its tick rate.
const SERVER_LIMIT: u16 = 8;

/// Every client draws in a window of its own, so this protects the graphics
/// memory, which each of them fills with its own swapchain and textures.
const CLIENT_LIMIT: u16 = 16;

/// A bot draws nothing and leaves the graphics memory alone, so this protects
/// the main memory: each is a process with the scripts and the world loaded.
const BOT_LIMIT: u16 = 32;

/// What a plan says of a number it has no use for.
const UNUSED: PresetCount = PresetCount { default: 0, limit: 0 };

/// One dedicated server, with clients in windows and bots without.
pub(crate) const SERVER_AND_CLIENTS: PlayPreset = PlayPreset {
    package: PACKAGE,
    name: "Server + clients",
    counts: PresetCounts {
        servers: UNUSED,
        clients: PresetCount {
            default: 1,
            limit: CLIENT_LIMIT,
        },
        bots: PresetCount {
            default: 0,
            limit: BOT_LIMIT,
        },
    },
    plan: server_and_clients,
};

/// One player's game that others join, for a game that calls `StartHost`.
pub(crate) const HOST_AND_CLIENTS: PlayPreset = PlayPreset {
    package: PACKAGE,
    name: "Host + clients",
    counts: PresetCounts {
        servers: UNUSED,
        clients: PresetCount {
            default: 1,
            limit: CLIENT_LIMIT,
        },
        bots: UNUSED,
    },
    plan: host_and_clients,
};

/// Several dedicated servers, with the clients dealt out over them.
pub(crate) const SERVERS_AND_CLIENTS: PlayPreset = PlayPreset {
    package: PACKAGE,
    name: "Servers + clients",
    counts: PresetCounts {
        servers: PresetCount {
            default: 2,
            limit: SERVER_LIMIT,
        },
        clients: PresetCount {
            default: 2,
            limit: CLIENT_LIMIT,
        },
        bots: UNUSED,
    },
    plan: servers_and_clients,
};

const SERVER: &str = "server";
const HOST: &str = "host";
const CLIENT: &str = "client";
const BOT: &str = "bot";

type MadePlan = Result<PlayPlan, Box<dyn Error + Send + Sync>>;

fn server_and_clients(_project_root: &Path, counts: PresetCounts<u16>) -> MadePlan {
    Ok(plan_of(vec![
        listening(SERVER, RuntimeRole::Server, 1),
        connecting(CLIENT, InstanceView::Window, counts.clients, SERVER),
        connecting(BOT, InstanceView::Headless, counts.bots, SERVER),
    ]))
}

fn host_and_clients(_project_root: &Path, counts: PresetCounts<u16>) -> MadePlan {
    Ok(plan_of(vec![
        listening(HOST, RuntimeRole::Client, 1),
        connecting(CLIENT, InstanceView::Window, counts.clients, HOST),
    ]))
}

/// The clients of one server are not next to each other in the count, so each
/// client is an instance of its own, named as a count names it.
fn servers_and_clients(_project_root: &Path, counts: PresetCounts<u16>) -> MadePlan {
    if counts.servers == 0 {
        return Err("it needs at least one server".into());
    }
    let mut games = vec![listening(SERVER, RuntimeRole::Server, counts.servers)];
    games.extend((0..counts.clients).map(|client| {
        connecting(
            &counted(CLIENT, client, counts.clients),
            InstanceView::Window,
            1,
            &counted(SERVER, client % counts.servers, counts.servers),
        )
    }));
    Ok(plan_of(games))
}

/// The plan of `games`, without those there are none of.
fn plan_of(mut games: Vec<InstanceSpec>) -> PlayPlan {
    games.retain(|game| game.count > 0);
    PlayPlan { instances: games }
}

/// The name a plan gives the game `index`, from 0, of `count` games `name`.
fn counted(name: &str, index: u16, count: u16) -> String {
    if count == 1 {
        name.to_owned()
    } else {
        format!("{name}-{}", index + 1)
    }
}

/// Games that clients connect to. The end of one ends the plan, because its
/// clients have nothing left to play on.
fn listening(name: &str, role: RuntimeRole, count: u16) -> InstanceSpec {
    InstanceSpec {
        essential: true,
        ..game(
            name,
            role,
            count,
            [
                ("net.listen", "quic://127.0.0.1:0".to_owned()),
                ("net.quic.identity", "dev".to_owned()),
            ],
        )
    }
}

/// Clients of the one game `server`.
fn connecting(name: &str, view: InstanceView, count: u16, server: &str) -> InstanceSpec {
    InstanceSpec {
        view: Some(view),
        ..game(
            name,
            RuntimeRole::Client,
            count,
            [
                ("net.connect", format!("{{{server}:net.bound.quic}}")),
                ("net.quic.trust", format!("pin:{{{server}:net.quic.pin}}")),
            ],
        )
    }
}

fn game<const N: usize>(name: &str, role: RuntimeRole, count: u16, launch: [(&str, String); N]) -> InstanceSpec {
    InstanceSpec {
        name: name.to_owned(),
        count,
        role,
        target: InstanceTarget::Native,
        world: None,
        view: None,
        essential: false,
        launch: launch.map(|(key, value)| (key.to_owned(), value)).into(),
    }
}
