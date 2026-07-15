use std::hint::black_box;
use std::net::SocketAddr;

use acacia_app::App;
use acacia_ecs::Component;
use acacia_net::core::plugin::TransportChoice;
use acacia_net::core::transport::loopback::LoopbackFabric;
use acacia_net::replication::{ReplicationAcks, ReplicationPlugin};
use acacia_net::{Net, NetPlugin, Replicated};
use criterion::{criterion_group, criterion_main, Criterion};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Component, Replicated, Serialize, Deserialize)]
struct StressState {
    value: u64,
    generation: u64,
}

fn addr(port: u16) -> SocketAddr {
    format!("127.0.0.1:{port}").parse().unwrap()
}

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
    app.run_once();
    app
}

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

fn bench_large_sparse_replication(c: &mut Criterion) {
    const ENTITY_COUNT: usize = 16_384;
    const CHANGED_PER_TICK: usize = 32;

    let fabric = LoopbackFabric::new();
    let mut server = server(&fabric);
    let mut client = client(&fabric);
    client.world.resource::<Net>().connect(addr(7450)).unwrap();
    assert!(pump_until(
        &mut server,
        &mut client,
        50,
        |server, _client| { !server.world.resource::<Net>().connections().is_empty() }
    ));

    let mut entities = Vec::with_capacity(ENTITY_COUNT);
    for index in 0..ENTITY_COUNT {
        let entity = server.world.spawn();
        server.world.insert(
            entity,
            StressState {
                value: index as u64,
                generation: 0,
            },
        );
        assert_eq!(client.world.spawn(), entity);
        entities.push(entity);
    }

    let connection = server.world.resource::<Net>().connections()[0];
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

    let mut first = 0usize;
    c.bench_function("replication_sparse_16k_entities_32_changed", |b| {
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
                    .get_component::<StressState>(entities[first])
                    .map(|state| state.generation),
            );
        });
    });
}

criterion_group!(benches, bench_large_sparse_replication);
criterion_main!(benches);
