//! A server app and the client apps that replicate script state with it over loopback sessions.

use acacia_net::SessionRole;
use acacia_net::engine::NetSessionEngine as _;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use acacia_app::App;
use acacia_core::Resource;
use acacia_ecs::Phase;
use acacia_net::core::transport::loopback::LoopbackFabric;
use acacia_net::engine::loopback_transport;
use acacia_net::replication::{ReplicationPlugin, ReplicationStatus};
use acacia_net::{NetPlugin, NetSession};
use acacia_script_host::runners::{run_native_late_update, run_native_update};
use acacia_script_time::schedule_sets::{NATIVE_SCRIPTS_LATE_UPDATE_SET, NATIVE_SCRIPTS_UPDATE_SET};

use super::*;

const SERVER_ADDRESS: SocketAddr = address(1);

/// The most ticks one exchange may take before a test gives up on it.
const MAX_TICKS: usize = 50;

const fn address(port: u16) -> SocketAddr {
    SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port)
}

/// The registry of the scripts an app holds, for the systems that run them.
struct LinkedScripts(Arc<NativeScriptRegistry>);

impl Resource for LinkedScripts {}

/// Runs a side's scripts in their stages, as the runtime does. The update pass starts a script,
/// and only a started script has late updates.
pub(crate) fn run_scripts(app: &mut App) {
    let registry = app.world.resource::<LinkedScripts>().0.clone();
    let late_registry = registry.clone();
    app.add_exclusive_system_to_set(Phase::Update, NATIVE_SCRIPTS_UPDATE_SET, move |world: &mut World| {
        run_native_update(world, &registry);
    });
    app.add_exclusive_system_to_set(
        Phase::LateUpdate,
        NATIVE_SCRIPTS_LATE_UPDATE_SET,
        move |world: &mut World| {
            run_native_late_update(world, &late_registry);
        },
    );
}

/// One end of a session: an app around a script fixture's world.
pub(crate) struct Side {
    pub(crate) app: App,
    registry: Arc<NativeScriptRegistry>,
    component: ComponentTypeId,
}

impl Side {
    fn new(fabric: &LoopbackFabric, local: SocketAddr, install: impl FnOnce(&mut App)) -> Self {
        let Fixture {
            world,
            registry,
            component,
            ..
        } = Fixture::new(false);
        let mut app = App::new();
        app.world = world;
        app.world.insert_resource(LinkedScripts(registry.clone()));
        app.add_plugin(
            NetPlugin::new()
                .transport(loopback_transport(fabric.clone(), local))
                .same_thread(),
        );
        install(&mut app);
        app.add_plugin(ReplicationPlugin);
        Self {
            app,
            registry,
            component,
        }
    }

    fn start_server(fabric: &LoopbackFabric, install: impl FnOnce(&mut App)) -> Self {
        let mut server = Self::new(fabric, SERVER_ADDRESS, install);
        server
            .app
            .world
            .resource::<NetSession>()
            .start_authority_at(SessionRole::Server, SERVER_ADDRESS, None)
            .unwrap();
        server.app.update();
        server
    }

    pub(crate) fn spawn(&mut self, health: i32) -> Entity {
        let entity = self.app.world.spawn();
        self.write(entity, player(health));
        entity
    }

    /// Attaches every script that waits for it, as the runtime does at the end of a frame.
    pub(crate) fn attach_scripts(&mut self) {
        attach_scripts(&mut self.app.world, &self.registry);
    }

    pub(crate) fn read(&self, entity: Entity) -> Player {
        read_player(&self.app.world, self.component, entity)
    }

    pub(crate) fn write(&mut self, entity: Entity, value: Player) {
        write_player(&mut self.app.world, self.component, entity, value);
    }

    pub(crate) fn set_health(&mut self, entity: Entity, health: i32) {
        let value = Player {
            health,
            ..self.read(entity)
        };
        self.write(entity, value);
    }

    /// Has every late update of a script set its health.
    pub(crate) fn set_late_health(&mut self, entity: Entity, health: i32) {
        let value = Player {
            late_health: Some(health),
            ..self.read(entity)
        };
        self.write(entity, value);
    }

    /// Ticks a client, then attaches the scripts its new replicas brought.
    fn tick_client(&mut self) {
        self.app.update();
        self.attach_scripts();
    }

    fn connections(&self) -> Vec<ConnectionId> {
        self.app.world.resource::<NetSession>().connections()
    }

    fn peer_ready(&self, peer: ConnectionId) -> bool {
        self.app.world.resource::<ReplicationStatus>().peer_ready(peer)
    }
}

/// A client that joined a server, and how each end names the other.
pub(crate) struct Client {
    pub(crate) side: Side,
    /// The client, as the server names it.
    pub(crate) conn: ConnectionId,
    /// The server, as the client names it.
    pub(crate) upstream: ConnectionId,
}

impl Client {
    /// Joins `server` from `port` and ticks both until each is ready to exchange script state.
    fn join(fabric: &LoopbackFabric, port: u16, server: &mut Side, install: impl FnOnce(&mut App)) -> Self {
        let mut side = Side::new(fabric, address(port), install);
        let earlier = server.connections();
        side.app
            .world
            .resource::<NetSession>()
            .start_client_at(SERVER_ADDRESS, None)
            .unwrap();
        for _ in 0..MAX_TICKS {
            server.app.update();
            side.tick_client();
            let joined = server.connections().into_iter().find(|conn| !earlier.contains(conn));
            if let (Some(conn), [upstream]) = (joined, &side.connections()[..])
                && server.peer_ready(conn)
                && side.peer_ready(*upstream)
            {
                let upstream = *upstream;
                return Self { side, conn, upstream };
            }
        }
        panic!("the loopback session was not ready after {MAX_TICKS} ticks");
    }
}

/// Two connected sides, each ready to exchange script state.
pub(crate) struct ScriptSession {
    pub(crate) server: Side,
    pub(crate) client: Side,
    /// The client, as the server names it.
    pub(crate) conn: ConnectionId,
    /// The server, as the client names it.
    pub(crate) upstream: ConnectionId,
}

impl ScriptSession {
    /// Connects a server and a client on their own fabric. Each `install` adds plugins between the
    /// network plugin and script replication, where the runtime adds them.
    pub(crate) fn connect(install_server: impl FnOnce(&mut App), install_client: impl FnOnce(&mut App)) -> Self {
        let fabric = LoopbackFabric::new();
        let mut server = Side::start_server(&fabric, install_server);
        let Client { side, conn, upstream } = Client::join(&fabric, 2, &mut server, install_client);
        Self {
            server,
            client: side,
            conn,
            upstream,
        }
    }

    pub(crate) fn tick(&mut self) {
        self.server.app.update();
        self.client.tick_client();
    }

    /// Ticks until `condition` holds, and says whether it did.
    #[must_use]
    pub(crate) fn pump_until(&mut self, mut condition: impl FnMut(&Self) -> bool) -> bool {
        (0..MAX_TICKS).any(|_| {
            self.tick();
            condition(self)
        })
    }

    /// The client's live replica of a server entity.
    pub(crate) fn replica(&self, entity: Entity) -> Option<Entity> {
        replica(&self.server, &self.client, self.upstream, entity)
    }
}

/// A server and several clients, each ready to exchange script state with it.
pub(crate) struct ScriptParty {
    pub(crate) server: Side,
    pub(crate) clients: Vec<Client>,
}

impl ScriptParty {
    pub(crate) fn connect(clients: u16) -> Self {
        let fabric = LoopbackFabric::new();
        let mut server = Side::start_server(&fabric, |_| {});
        let clients = (0..clients)
            .map(|index| Client::join(&fabric, 2 + index, &mut server, |_| {}))
            .collect();
        Self { server, clients }
    }

    /// Ticks until `condition` holds, and says whether it did.
    #[must_use]
    pub(crate) fn pump_until(&mut self, mut condition: impl FnMut(&Self) -> bool) -> bool {
        (0..MAX_TICKS).any(|_| {
            self.server.app.update();
            for client in &mut self.clients {
                client.side.tick_client();
            }
            condition(self)
        })
    }

    /// One client's live replica of a server entity.
    pub(crate) fn replica(&self, client: usize, entity: Entity) -> Option<Entity> {
        let client = &self.clients[client];
        replica(&self.server, &client.side, client.upstream, entity)
    }
}

fn replica(server: &Side, client: &Side, upstream: ConnectionId, entity: Entity) -> Option<Entity> {
    let network_id = server.app.world.resource::<NetworkEntityRegistry>().id_for(entity)?;
    client
        .app
        .world
        .resource::<NetworkEntityMappings>()
        .resolve(upstream, network_id)
}
