//! The networking plugins build into one schedule whose passes run in the canonical order.
//!
//! Each test adds a peer system to the named sets and records the order in which one tick runs
//! them, so it observes the graph that the plugins' `configure_set_order` edges make. Two systems
//! with no edge between them run in the order they were added.

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use acacia_app::App;
use acacia_core::Resource;
use acacia_ecs::{Phase, ResMut};
use acacia_net::authority::AuthorityPlugin;
use acacia_net::core::plugin::TransportChoice;
use acacia_net::core::transport::loopback::LoopbackFabric;
use acacia_net::interest::{InterestConfig, InterestPlugin, InterestTracker};
use acacia_net::replication::{ECS_IR_APPLY_SET, ECS_IR_EMIT_SET, EcsIrReplicationPlugin, EcsIrReplicationStatus};
use acacia_net::{NET_VALIDATE_SET, NetPlugin, SessionRole, ValidationStats};
use acacia_script_time::schedule_sets::{NATIVE_SCRIPTS_DECLARED_LATE_SET, NATIVE_SCRIPTS_LATE_UPDATE_SET};

use crate::script_support::session::{ScriptSession, Side};

fn addr(port: u16) -> SocketAddr {
    format!("127.0.0.1:{port}").parse().unwrap()
}

/// The labels of the peer systems that ran, in the order they ran.
#[derive(Default, Clone)]
struct OrderingLog(Arc<Mutex<Vec<&'static str>>>);

impl Resource for OrderingLog {}

impl OrderingLog {
    fn snapshot(&self) -> Vec<&'static str> {
        self.0.lock().expect("OrderingLog poisoned").clone()
    }
}

/// The modules that stand between the network plugin and script replication.
fn add_modules(app: &mut App) {
    app.add_plugin(AuthorityPlugin::new());
    app.add_plugin(InterestPlugin::new(InterestTracker::new(InterestConfig::new(1000.0))));
}

/// An app with the network plugin alone, on a fabric of its own.
fn networked_app(port: u16) -> App {
    let mut app = App::new();
    app.add_plugin(
        NetPlugin::new()
            .transport(TransportChoice::Loopback {
                fabric: LoopbackFabric::new(),
                local: addr(port),
            })
            .same_thread(),
    );
    app
}

/// The order in which one tick runs a peer system of each set of `phase`. The peers are added
/// last to first, so only the plugins' edges can put them in the order of `sets`.
fn phase_order(app: &mut App, phase: Phase, sets: &[&'static str]) -> Vec<&'static str> {
    let log = OrderingLog::default();
    app.add_resource(log.clone());
    for &set in sets.iter().rev() {
        app.schedule
            .add_system_to_set(phase, set, move |log: ResMut<OrderingLog>| {
                log.0.lock().unwrap().push(set);
            });
    }
    app.update();
    log.snapshot()
}

fn late_update_order(app: &mut App, sets: &[&'static str]) -> Vec<&'static str> {
    phase_order(app, Phase::LateUpdate, sets)
}

#[test]
fn script_replication_applies_what_the_same_frame_received() {
    let mut app = networked_app(9406);
    app.add_plugin(EcsIrReplicationPlugin);

    let sets = ["net_drain", "net_replication_transport_receive", ECS_IR_APPLY_SET];
    assert_eq!(phase_order(&mut app, Phase::EarlyUpdate, &sets), sets);
}

/// The disconnect cleanups read the events that the drain of the same frame sent.
#[test]
fn disconnect_cleanups_run_after_the_drain() {
    for cleanup in [NET_VALIDATE_SET, "net_interest"] {
        let mut app = networked_app(9407);
        add_modules(&mut app);
        let sets = ["net_drain", cleanup];
        assert_eq!(phase_order(&mut app, Phase::EarlyUpdate, &sets), sets);
    }
}

#[test]
fn script_replication_late_update_order_is_canonical() {
    let mut app = networked_app(9400);
    add_modules(&mut app);
    app.add_plugin(EcsIrReplicationPlugin);

    let sets = [
        "net_interest",
        ECS_IR_EMIT_SET,
        "net_replication_transport_send",
        "net_flush",
    ];
    assert_eq!(late_update_order(&mut app, &sets), sets);
}

/// Checks the order of `sets` in an app that validates and one that adds the same plugins in
/// reverse.
fn assert_order_with_validation(sets: &[&'static str]) {
    let mut authority_first = networked_app(9401);
    authority_first.add_plugin(AuthorityPlugin::new());
    authority_first.add_plugin(EcsIrReplicationPlugin);
    assert_eq!(late_update_order(&mut authority_first, sets), sets, "authority first");

    let mut replication_first = networked_app(9402);
    replication_first.add_plugin(EcsIrReplicationPlugin);
    replication_first.add_plugin(AuthorityPlugin::new());
    assert_eq!(
        late_update_order(&mut replication_first, sets),
        sets,
        "replication first"
    );
}

#[test]
fn validation_runs_before_script_emission_in_either_plugin_order() {
    assert_order_with_validation(&[NET_VALIDATE_SET, ECS_IR_EMIT_SET, "net_flush"]);
}

/// The sets that run the late updates of Rust scripts. Neither is ordered against the other.
const RUST_SCRIPT_LATE_SETS: [&str; 2] = [NATIVE_SCRIPTS_LATE_UPDATE_SET, NATIVE_SCRIPTS_DECLARED_LATE_SET];

#[test]
fn rust_script_late_updates_run_before_validation_in_either_plugin_order() {
    for scripts in RUST_SCRIPT_LATE_SETS {
        assert_order_with_validation(&[scripts, NET_VALIDATE_SET, ECS_IR_EMIT_SET, "net_flush"]);
    }
}

#[test]
fn rust_script_late_updates_run_before_emission_without_validation() {
    for scripts in RUST_SCRIPT_LATE_SETS {
        let mut app = networked_app(9405);
        app.add_plugin(EcsIrReplicationPlugin);
        let sets = [scripts, ECS_IR_EMIT_SET, "net_flush"];
        assert_eq!(late_update_order(&mut app, &sets), sets);
    }
}

#[test]
fn validation_runs_without_script_replication() {
    let mut app = networked_app(9403);
    app.add_plugin(AuthorityPlugin::new());
    app.update();
    assert_eq!(app.world.resource::<ValidationStats>().passes, 1);
}

#[test]
fn script_emission_keeps_its_place_without_validation() {
    let mut app = networked_app(9404);
    app.add_plugin(EcsIrReplicationPlugin);
    let sets = [ECS_IR_EMIT_SET, "net_flush"];
    assert_eq!(late_update_order(&mut app, &sets), sets);
}

fn assert_ticks_as(mut session: ScriptSession, side: fn(&ScriptSession) -> &Side, role: SessionRole) {
    for _ in 0..3 {
        session.tick();
    }
    let status = side(&session).app.world.resource::<EcsIrReplicationStatus>();
    assert_eq!(status.role(), role);
    assert_eq!(status.ready_peers(), 1);
    assert_eq!(status.last_error(), None);
}

#[test]
fn server_modules_build_and_tick_together() {
    let session = ScriptSession::connect(add_modules, |_| {});
    assert_ticks_as(session, |session| &session.server, SessionRole::Server);
}

#[test]
fn client_modules_build_and_tick_together() {
    let session = ScriptSession::connect(|_| {}, add_modules);
    assert_ticks_as(session, |session| &session.client, SessionRole::Client);
}
