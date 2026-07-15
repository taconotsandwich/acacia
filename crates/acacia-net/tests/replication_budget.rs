#![cfg(feature = "replication")]

use std::net::SocketAddr;

use acacia_app::App;
use acacia_core::ComponentTypeId;
use acacia_ecs::Component;
use acacia_net::core::codec::MAX_FRAME_BYTES;
use acacia_net::core::plugin::TransportChoice;
use acacia_net::core::transport::loopback::LoopbackFabric;
use acacia_net::replication::{
    ReplicationAcks, ReplicationBudgets, ReplicationMessage, ReplicationPlugin,
};
use acacia_net::{Net, NetPlugin, Replicated};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Component, Replicated, Serialize, Deserialize)]
struct BudgetValue {
    text: String,
}

fn addr(port: u16) -> SocketAddr {
    format!("127.0.0.1:{port}").parse().unwrap()
}

fn make_server(fabric: &LoopbackFabric, port: u16) -> App {
    let mut app = App::new();
    let net = NetPlugin::new()
        .transport(TransportChoice::Loopback {
            fabric: fabric.clone(),
            local: addr(port),
        })
        .same_thread();
    let replication = ReplicationPlugin::server(&net);
    replication.replicate::<BudgetValue>();
    app.add_plugin(net);
    app.add_plugin(replication);
    app.run_once();
    app
}

fn make_client(fabric: &LoopbackFabric, port: u16) -> App {
    let mut app = App::new();
    let net = NetPlugin::new()
        .transport(TransportChoice::Loopback {
            fabric: fabric.clone(),
            local: addr(port),
        })
        .same_thread();
    let replication = ReplicationPlugin::client(&net);
    replication.replicate::<BudgetValue>();
    app.add_plugin(net);
    app.add_plugin(replication);
    app.run_once();
    app
}

fn pump_until(
    server: &mut App,
    client: &mut App,
    mut condition: impl FnMut(&App, &App) -> bool,
    limit: usize,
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

#[test]
fn temporary_frame_budget_defers_then_recovers_without_mutation() {
    let fabric = LoopbackFabric::new();
    let mut server = make_server(&fabric, 7180);
    let mut client = make_client(&fabric, 7181);
    client.world.resource::<Net>().connect(addr(7180)).unwrap();
    assert!(pump_until(
        &mut server,
        &mut client,
        |server, _client| !server.world.resource::<Net>().connections().is_empty(),
        50,
    ));

    server
        .world
        .resource_mut::<ReplicationBudgets>()
        .max_frame_bytes_per_message = ReplicationMessage::single_entry_frame_len(8);
    let entity = server.world.spawn();
    server.world.insert(
        entity,
        BudgetValue {
            text: "x".repeat(128),
        },
    );
    assert_eq!(client.world.spawn(), entity);

    for _ in 0..8 {
        server.update();
        client.update();
    }

    let connection = server.world.resource::<Net>().connections()[0];
    let state = server
        .world
        .resource::<ReplicationAcks>()
        .get(connection)
        .unwrap();
    assert!(!state.is_oversized((entity, ComponentTypeId::of::<BudgetValue>())));
    assert!(state.pending_records().is_empty());
    assert!(client.world.get_component::<BudgetValue>(entity).is_none());

    server
        .world
        .resource_mut::<ReplicationBudgets>()
        .max_frame_bytes_per_message = MAX_FRAME_BYTES;

    assert!(pump_until(
        &mut server,
        &mut client,
        |_server, client| client.world.get_component::<BudgetValue>(entity).is_some(),
        50,
    ));
    assert_eq!(
        client
            .world
            .get_component::<BudgetValue>(entity)
            .unwrap()
            .text,
        "x".repeat(128)
    );
}
