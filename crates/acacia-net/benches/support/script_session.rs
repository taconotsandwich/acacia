//! A server and a client that replicate one script type over a loopback session.

use acacia_net::SessionRole;
use acacia_net::engine::NetSessionEngine as _;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::ops::Range;
use std::sync::Arc;

use acacia_app::App;
use acacia_ecs::{Borrow, ComponentTypeId, Entity, World, WorldAccess};
use acacia_net::core::net::ConnectionId;
use acacia_net::core::transport::loopback::LoopbackFabric;
use acacia_net::engine::loopback_transport;
use acacia_net::replication::entity::{NetworkEntityMappings, NetworkEntityRegistry};
use acacia_net::replication::script::NativeScriptReplication;
use acacia_net::replication::{ReplicationPlugin, ReplicationStatus};
use acacia_net::{NetPlugin, NetSession};
use acacia_script_fields::{PendingScriptFields, ScriptReferenceTable};
use acacia_script_host::{
    access::read_component, attach::attach_pending_native_scripts, registry::NativeScriptRegistry,
    storage::register_script_components, teardown::install_native_script_teardown_observer,
};
use acacia_script_rs::script::script;
use acacia_scripting_core::ManagedScriptStore;
use acacia_scripting_core::script_packet::ScriptStorageEpoch;

pub(crate) const ENTITY_COUNT: usize = 16_384;

/// The most ticks the session may take to connect, or to bring every entity to the client.
const MAX_SETUP_TICKS: usize = 256;

const SERVER_ADDRESS: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 1);
const CLIENT_ADDRESS: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 2);

#[script]
#[derive(Clone, Debug, Default, PartialEq)]
struct StressState {
    #[replicated]
    value: u64,
    #[replicated]
    generation: u64,
}

struct Side {
    app: App,
    registry: Arc<NativeScriptRegistry>,
    component: ComponentTypeId,
}

impl Side {
    fn new(fabric: &LoopbackFabric, local: SocketAddr) -> Self {
        let mut world = World::new();
        world.register_component::<acacia_net::authority::NetworkOwner>("NetworkOwner");
        PendingScriptFields::register(&mut world);
        ScriptReferenceTable::register(&mut world);
        world.insert_resource(ManagedScriptStore::new());
        world.insert_resource(ScriptStorageEpoch::default());
        world.insert_resource(NetworkEntityRegistry::new());
        world.insert_resource(NetworkEntityMappings::new());
        let mut registry = NativeScriptRegistry::new();
        registry.register_linked(None).unwrap();
        register_script_components(&mut world, &mut registry).unwrap();
        let registry = Arc::new(registry);
        let component = registry.iter().next().unwrap().component_type_id().unwrap();
        install_native_script_teardown_observer(&mut world, registry.clone());
        world.insert_resource(NativeScriptReplication::new(registry.clone()).unwrap());

        let mut app = App::new();
        app.world = world;
        app.add_plugin(
            NetPlugin::new()
                .transport(loopback_transport(fabric.clone(), local))
                .same_thread(),
        );
        app.add_plugin(ReplicationPlugin);
        Self {
            app,
            registry,
            component,
        }
    }

    fn session(&self) -> Borrow<'_, NetSession> {
        self.app.world.resource::<NetSession>()
    }

    /// The only connection, once script state can be exchanged over it.
    fn ready_peer(&self) -> Option<ConnectionId> {
        match self.session().connections()[..] {
            [peer] if self.app.world.resource::<ReplicationStatus>().peer_ready(peer) => Some(peer),
            _ => None,
        }
    }

    fn spawn(&mut self, state: StressState) -> Entity {
        let entity = self.app.world.spawn();
        self.app
            .world
            .add_boxed_component_by_id(entity, self.component, Box::new(state))
            .unwrap();
        entity
    }

    fn read(&self, entity: Entity) -> Option<StressState> {
        read_component::<StressState>(WorldAccess::from_shared(&self.app.world), entity, self.component)
            .map(|state| state.clone())
    }

    /// Changes the script in place, as one of its own callbacks would.
    fn advance_generation(&mut self, entity: Entity) {
        WorldAccess::from_world(&mut self.app.world)
            .with_component_mut_by_id(entity, self.component, |mut slot| {
                slot.typed_mut::<StressState>()
                    .expect("the column stores the script")
                    .generation += 1;
            })
            .expect("a spawned entity keeps its script");
    }

    /// Attaches the scripts that arrived, as the runtime does at the end of a frame.
    fn attach_scripts(&mut self) {
        let report = attach_pending_native_scripts(&mut self.app.world, &self.registry);
        assert!(report.failures.is_empty(), "{:?}", report.failures);
    }
}

/// A connected server and client that both hold every entity.
pub(crate) struct ScriptSession {
    server: Side,
    client: Side,
    entities: Vec<Entity>,
    /// The client's replica of each server entity, in the same order.
    replicas: Vec<Entity>,
}

impl ScriptSession {
    /// Connects the two sides and replicates `ENTITY_COUNT` scripts, then asserts that the client
    /// holds each of them with the server's values.
    pub(crate) fn connect(seed: u64) -> Self {
        let fabric = LoopbackFabric::new();
        let mut server = Side::new(&fabric, SERVER_ADDRESS);
        server
            .session()
            .start_authority_at(SessionRole::Server, SERVER_ADDRESS, None)
            .unwrap();
        server.app.update();
        let mut client = Side::new(&fabric, CLIENT_ADDRESS);
        client.session().start_client_at(SERVER_ADDRESS, None).unwrap();
        let upstream = pump_until(&mut server, &mut client, |server, client| {
            server.ready_peer().and(client.ready_peer())
        })
        .expect("the session must be ready to exchange script state");

        let entities: Vec<_> = (0..ENTITY_COUNT)
            .map(|index| {
                server.spawn(StressState {
                    value: seed.wrapping_add(index as u64),
                    generation: 0,
                })
            })
            .collect();
        let replicas = pump_until(&mut server, &mut client, |server, client| {
            replicas(server, client, upstream, &entities)
        })
        .expect("the client must hold every entity");

        let session = Self {
            server,
            client,
            entities,
            replicas,
        };
        session.assert_client_matches_server();
        session
    }

    /// Changes the scripts in `changed` on the server, then ticks the server and the client once.
    pub(crate) fn change_and_tick(&mut self, changed: Range<usize>) {
        for entity in &self.entities[changed] {
            self.server.advance_generation(*entity);
        }
        self.server.app.update();
        self.client.app.update();
    }

    /// The generation the client holds for one entity.
    pub(crate) fn client_generation(&self, index: usize) -> u64 {
        self.client
            .read(self.replicas[index])
            .expect("a replica keeps its script")
            .generation
    }

    /// Asserts that one [`Self::change_and_tick`] brings every change to the client.
    pub(crate) fn assert_change_reaches_client(&mut self, changed: Range<usize>) {
        let before: Vec<_> = changed.clone().map(|index| self.client_generation(index)).collect();
        self.change_and_tick(changed.clone());
        for (index, before) in changed.zip(before) {
            assert_eq!(self.client_generation(index), before + 1, "entity {index}");
        }
        self.assert_client_matches_server();
    }

    fn assert_client_matches_server(&self) {
        assert_eq!(self.replicas.len(), ENTITY_COUNT);
        for (entity, replica) in self.entities.iter().zip(&self.replicas) {
            let state = self.server.read(*entity);
            assert!(state.is_some(), "the server must hold {entity:?}");
            assert_eq!(self.client.read(*replica), state, "replica of {entity:?}");
        }
    }
}

/// Ticks both sides until `condition` yields a value, or `None` after [`MAX_SETUP_TICKS`].
fn pump_until<T>(server: &mut Side, client: &mut Side, condition: impl Fn(&Side, &Side) -> Option<T>) -> Option<T> {
    (0..MAX_SETUP_TICKS).find_map(|_| {
        server.app.update();
        client.app.update();
        client.attach_scripts();
        condition(server, client)
    })
}

/// The client's replica of each entity, once it holds the script of every one.
fn replicas(server: &Side, client: &Side, upstream: ConnectionId, entities: &[Entity]) -> Option<Vec<Entity>> {
    let identities = server.app.world.resource::<NetworkEntityRegistry>();
    let mappings = client.app.world.resource::<NetworkEntityMappings>();
    entities
        .iter()
        .map(|entity| {
            let replica = mappings.resolve(upstream, identities.id_for(*entity)?)?;
            client.read(replica).map(|_| replica)
        })
        .collect()
}
