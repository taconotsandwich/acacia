#[cfg(not(target_arch = "wasm32"))]
use std::hint::black_box;
#[cfg(not(target_arch = "wasm32"))]
use std::net::SocketAddr;

#[cfg(not(target_arch = "wasm32"))]
use acacia_app::App;
#[cfg(not(target_arch = "wasm32"))]
use acacia_ecs::Component;
#[cfg(not(target_arch = "wasm32"))]
use acacia_net::core::plugin::TransportChoice;
#[cfg(not(target_arch = "wasm32"))]
use acacia_net::core::transport::loopback::LoopbackFabric;
#[cfg(not(target_arch = "wasm32"))]
use acacia_net::replication::{
    NetworkEntityMappings, NetworkEntityRegistry, ReplicationAcks, ReplicationPlugin,
};
#[cfg(not(target_arch = "wasm32"))]
use acacia_net::{NetPlugin, NetworkSession, Replicated};
#[cfg(not(target_arch = "wasm32"))]
use criterion::{Criterion, criterion_main};
#[cfg(not(target_arch = "wasm32"))]
use serde::{Deserialize, Serialize};

#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, PartialEq, Component, Replicated, Serialize, Deserialize)]
struct StressState {
    value: u64,
    generation: u64,
}

#[cfg(not(target_arch = "wasm32"))]
fn addr(port: u16) -> SocketAddr {
    format!("127.0.0.1:{port}").parse().unwrap()
}

#[cfg(not(target_arch = "wasm32"))]
fn server(fabric: &LoopbackFabric) -> App {
    let mut app = App::new();
    let net = NetPlugin::new()
        .transport(TransportChoice::Loopback {
            fabric: fabric.clone(),
            local: addr(7450),
        })
        .same_thread();
    let replication = ReplicationPlugin::server(&net);
    replication.replicate::<StressState>();
    app.add_plugin(net);
    app.add_plugin(replication);
    app.world
        .resource::<NetworkSession>()
        .start_server(addr(7450))
        .expect("start server");
    app.run_once();
    app
}

#[cfg(not(target_arch = "wasm32"))]
fn client(fabric: &LoopbackFabric) -> App {
    let mut app = App::new();
    let net = NetPlugin::new()
        .transport(TransportChoice::Loopback {
            fabric: fabric.clone(),
            local: addr(7451),
        })
        .same_thread();
    let replication = ReplicationPlugin::client(&net);
    replication.replicate::<StressState>();
    app.add_plugin(net);
    app.add_plugin(replication);
    app.run_once();
    app
}

#[cfg(not(target_arch = "wasm32"))]
fn pump_until(
    server: &mut App,
    client: &mut App,
    limit: usize,
    condition: impl Fn(&App, &App) -> bool,
) -> bool {
    for _ in 0..limit {
        server.update();
        client.update();
        if condition(server, client) {
            return true;
        }
    }
    false
}

#[cfg(not(target_arch = "wasm32"))]
fn bench_large_sparse_replication(c: &mut Criterion<acacia_benchmark_support::Instructions>) {
    let samples = acacia_benchmark_support::BenchmarkSamples::require(&["sample-core"])
        .expect("core sample must be valid before network benchmarks run");
    let sample_seed = samples.workload_seed("sample-core").unwrap();
    const ENTITY_COUNT: usize = 16_384;
    const CHANGED_PER_TICK: usize = 32;

    let fabric = LoopbackFabric::new();
    let mut server = server(&fabric);
    let mut client = client(&fabric);
    client
        .world
        .resource::<NetworkSession>()
        .connect(addr(7450))
        .unwrap();
    assert!(pump_until(
        &mut server,
        &mut client,
        50,
        |server, _client| {
            !server
                .world
                .resource::<NetworkSession>()
                .connections()
                .is_empty()
        }
    ));

    let mut entities = Vec::with_capacity(ENTITY_COUNT);
    for index in 0..ENTITY_COUNT {
        let entity = server.world.spawn();
        server.world.insert(
            entity,
            StressState {
                value: sample_seed.wrapping_add(index as u64),
                generation: 0,
            },
        );
        entities.push(entity);
    }

    let connection = server.world.resource::<NetworkSession>().connections()[0];
    assert!(pump_until(
        &mut server,
        &mut client,
        256,
        |server, _client| {
            server
                .world
                .resource::<ReplicationAcks>()
                .get(connection)
                .is_some_and(|state| {
                    state.baselines.len() == ENTITY_COUNT && state.pending_records().is_empty()
                })
        }
    ));
    let client_peer = client.world.resource::<NetworkSession>().connections()[0];
    let client_entities = entities
        .iter()
        .map(|entity| {
            let network_id = server
                .world
                .resource::<NetworkEntityRegistry>()
                .id_for(*entity)
                .expect("replicated server entity must have a network identity");
            client
                .world
                .resource::<NetworkEntityMappings>()
                .resolve(client_peer, network_id)
                .expect("acknowledged entity must have a client mapping")
        })
        .collect::<Vec<_>>();

    let mut first = 0usize;
    acacia_benchmark_support::criterion_case!(
        c,
        "network.replication-sparse.16k-entities-32-changed",
        |b| {
            b.iter(|| {
                for offset in 0..CHANGED_PER_TICK {
                    let entity = entities[(first + offset) % entities.len()];
                    server
                        .world
                        .get_component_mut::<StressState>(entity)
                        .unwrap()
                        .generation += 1;
                }
                first = (first + CHANGED_PER_TICK) % entities.len();
                server.update();
                client.update();
                black_box(
                    client
                        .world
                        .get_component::<StressState>(client_entities[first])
                        .map(|state| state.generation),
                );
            });
        },
    );
}

#[cfg(not(target_arch = "wasm32"))]
acacia_benchmark_support::instruction_group!(benches, bench_large_sparse_replication);
#[cfg(not(target_arch = "wasm32"))]
criterion_main!(benches);

#[cfg(target_arch = "wasm32")]
fn main() {}
