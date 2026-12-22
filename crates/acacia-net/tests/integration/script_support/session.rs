//! A server and a client app that replicate script state over a loopback session.

use std::net::SocketAddr;

use acacia_app::App;
use acacia_net::core::transport::loopback::LoopbackFabric;
use acacia_net::engine::loopback_transport;
use acacia_net::replication::{EcsIrReplicationPlugin, EcsIrReplicationStatus};
use acacia_net::{NetPlugin, NetSession};

use super::*;

/// The most ticks one exchange may take before a test gives up on it.
const MAX_TICKS: usize = 50;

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
        app.add_plugin(
            NetPlugin::new()
                .transport(loopback_transport(fabric.clone(), local))
                .same_thread(),
        );
        install(&mut app);
        app.add_plugin(EcsIrReplicationPlugin);
        Self {
            app,
            registry,
            component,
        }
    }

    pub(crate) fn spawn(&mut self, health: i32) -> Entity {
        let entity = self.app.world.spawn();
        write_player(&mut self.app.world, self.component, entity, player(health));
        entity
    }

    pub(crate) fn read(&self, entity: Entity) -> Player {
        read_player(&self.app.world, self.component, entity)
    }

    pub(crate) fn set_health(&mut self, entity: Entity, health: i32) {
        let value = Player {
            health,
            ..self.read(entity)
        };
        write_player(&mut self.app.world, self.component, entity, value);
    }

    fn connections(&self) -> Vec<ConnectionId> {
        self.app.world.resource::<NetSession>().connections()
    }

    fn peer_ready(&self, peer: ConnectionId) -> bool {
        self.app.world.resource::<EcsIrReplicationStatus>().peer_ready(peer)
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
        let server_address = SocketAddr::from(([127, 0, 0, 1], 1));
        let client_address = SocketAddr::from(([127, 0, 0, 1], 2));
        let mut server = Side::new(&fabric, server_address, install_server);
        let mut client = Side::new(&fabric, client_address, install_client);
        server
            .app
            .world
            .resource::<NetSession>()
            .start_server(server_address)
            .unwrap();
        server.app.update();
        client
            .app
            .world
            .resource::<NetSession>()
            .start_client(server_address)
            .unwrap();
        for _ in 0..MAX_TICKS {
            tick(&mut server, &mut client);
            if let ([conn], [upstream]) = (&server.connections()[..], &client.connections()[..])
                && server.peer_ready(*conn)
                && client.peer_ready(*upstream)
            {
                let (conn, upstream) = (*conn, *upstream);
                return Self {
                    server,
                    client,
                    conn,
                    upstream,
                };
            }
        }
        panic!("the loopback session was not ready after {MAX_TICKS} ticks");
    }

    pub(crate) fn tick(&mut self) {
        tick(&mut self.server, &mut self.client);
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
        let network_id = self
            .server
            .app
            .world
            .resource::<NetworkEntityRegistry>()
            .id_for(entity)?;
        self.client
            .app
            .world
            .resource::<NetworkEntityMappings>()
            .resolve(self.upstream, network_id)
    }
}

fn tick(server: &mut Side, client: &mut Side) {
    server.app.update();
    client.app.update();
    attach_scripts(&mut client.app.world, &client.registry);
}
