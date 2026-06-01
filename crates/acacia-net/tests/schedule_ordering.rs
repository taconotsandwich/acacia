//! Schedule-ordering regression tests for `AllPlugins`.
//!
//! W9_CORRECTNESS.md #9 noted that the canonical
//!
//! ```text
//! net_validate -> net_interest -> net_sync -> net_flush    (LateUpdate)
//! ```
//!
//! ordering established by [`acacia_net::AllPlugins`] is enforced through
//! named set labels on both regular and exclusive systems. This module checks
//! the public marker graph that mirrors those labels.
//!
//! Strategy:
//!
//! The exclusive systems that do the real work are anonymous
//! `Box<dyn FnMut>` values, so we cannot identify them by name from outside
//! the crate. We instead exercise the named-set markers that every module
//! registers (`net_validate_marker`, `net_interest_marker`,
//! `net_sync_marker`, `net_flush_marker`, `net_interp_marker`). These are
//! regular systems installed via `Schedule::add_system_to_set`; their run
//! order reflects the same set-ordering graph the exclusive systems use.
//!
//! By installing a peer system in each named set that records its
//! invocation order in a shared resource, we observe the actual run
//! sequence after a single tick.
//!
//! The explicit LateUpdate edges in the modules' `build` calls are:
//!
//! - `net_validate -> net_sync`  (from `AuthorityPlugin`)
//! - `net_interest -> net_sync`  (from `InterestPlugin`)
//! - `net_sync -> net_flush`      (from `ReplicationPlugin`)
//!
//! If a future contributor inverts one of the `configure_set_order` calls or
//! stops registering one of the markers, this test fails.
//!
//! `AllPlugins` is constructed with every module enabled by the
//! Cargo-feature gating below; modules whose features are not enabled
//! are simply omitted from the recorded sequence.

#![cfg(all(
    feature = "authority",
    feature = "interest",
    feature = "replication",
    feature = "interpolation",
    feature = "rpc",
))]

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use acacia_app::App;
use acacia_core::Resource;
use acacia_ecs::{Phase, ResMut};
use acacia_net::authority::AuthorityPlugin;
use acacia_net::core::plugin::TransportChoice;
use acacia_net::core::transport::loopback::LoopbackFabric;
use acacia_net::interest::{InterestConfig, InterestPlugin, InterestTracker};
use acacia_net::interpolation::InterpolationPlugin;
use acacia_net::replication::ReplicationPlugin;
use acacia_net::rpc::RpcPlugin;
use acacia_net::{AllPlugins, NetPlugin};

fn addr(port: u16) -> SocketAddr {
    format!("127.0.0.1:{port}").parse().unwrap()
}

/// Shared log of observed marker-system invocations. The peer systems
/// installed in each named set push their label here on every tick.
#[derive(Default, Clone)]
struct OrderingLog(Arc<Mutex<Vec<&'static str>>>);

impl Resource for OrderingLog {}

impl OrderingLog {
    fn snapshot(&self) -> Vec<&'static str> {
        self.0.lock().expect("OrderingLog poisoned").clone()
    }

    fn clear(&self) {
        self.0.lock().expect("OrderingLog poisoned").clear();
    }
}

// ---------------------------------------------------------------------------
// LateUpdate canonical ordering: net_validate -> net_interest -> net_sync
// -> net_flush.
// ---------------------------------------------------------------------------

#[test]
fn all_plugins_late_update_marker_order_is_canonical() {
    let fabric = LoopbackFabric::new();
    let mut app = App::new();

    let net = NetPlugin::new()
        .transport(TransportChoice::Loopback {
            fabric: fabric.clone(),
            local: addr(9100),
        })
        .same_thread();
    let rep = ReplicationPlugin::server(&net);
    let tracker = InterestTracker::new(InterestConfig::new(1000.0));

    // Build the canonical group. If a future contributor reorders the
    // plugins inside `AllPlugins::build`, the `configure_set_order`
    // edges installed by each plugin must still enforce the canonical
    // sequence: this test fails the moment the set-ordering graph
    // disagrees with the spec.
    app.add_plugins(AllPlugins {
        net,
        authority: Some(AuthorityPlugin::new()),
        interest: Some(InterestPlugin::new(tracker)),
        replication: Some(rep),
        interpolation: Some(InterpolationPlugin::new()),
        rpc: Some(RpcPlugin::server(&NetPlugin::new())),
    });

    // Install ordering log + peer marker systems AFTER AllPlugins so
    // they participate in the existing named-set ordering graph.
    let log = OrderingLog::default();
    app.add_resource(log.clone());

    // Peer systems for each canonical LateUpdate set. They record the
    // set label into the shared log.
    fn peer_net_validate(log: ResMut<OrderingLog>) {
        log.0.lock().unwrap().push("net_validate");
    }
    fn peer_net_interest(log: ResMut<OrderingLog>) {
        log.0.lock().unwrap().push("net_interest");
    }
    fn peer_net_sync(log: ResMut<OrderingLog>) {
        log.0.lock().unwrap().push("net_sync");
    }
    fn peer_net_flush(log: ResMut<OrderingLog>) {
        log.0.lock().unwrap().push("net_flush");
    }
    app.schedule
        .add_system_to_set(Phase::LateUpdate, "net_validate", peer_net_validate);
    app.schedule
        .add_system_to_set(Phase::LateUpdate, "net_interest", peer_net_interest);
    app.schedule
        .add_system_to_set(Phase::LateUpdate, "net_sync", peer_net_sync);
    app.schedule
        .add_system_to_set(Phase::LateUpdate, "net_flush", peer_net_flush);

    // Run a single tick and read back the recorded ordering.
    log.clear();
    app.update();

    let observed = log.snapshot();

    // All four markers must have fired in this tick.
    let net_validate_idx = observed
        .iter()
        .position(|s| *s == "net_validate")
        .unwrap_or_else(|| {
            panic!("expected net_validate marker to fire; observed sequence: {observed:?}")
        });
    let net_interest_idx = observed
        .iter()
        .position(|s| *s == "net_interest")
        .unwrap_or_else(|| {
            panic!("expected net_interest marker to fire; observed sequence: {observed:?}")
        });
    let net_sync_idx = observed
        .iter()
        .position(|s| *s == "net_sync")
        .unwrap_or_else(|| {
            panic!("expected net_sync marker to fire; observed sequence: {observed:?}")
        });
    // net_flush is registered by NetPlugin; just assert presence.
    assert!(
        observed.iter().any(|s| *s == "net_flush"),
        "expected net_flush marker to fire; observed sequence: {observed:?}"
    );

    let net_flush_idx = observed
        .iter()
        .position(|s| *s == "net_flush")
        .unwrap_or_else(|| {
            panic!("expected net_flush marker to fire; observed sequence: {observed:?}")
        });

    // The set-ordering edges installed by Authority, Interest, and
    // Replication demand that validate and interest both run before sync, and
    // sync runs before flush.
    assert!(
        net_validate_idx < net_sync_idx,
        "net_validate marker must run before net_sync marker (configure_set_order edge); \
         observed sequence: {observed:?}"
    );
    assert!(
        net_interest_idx < net_sync_idx,
        "net_interest marker must run before net_sync marker (configure_set_order edge); \
         observed sequence: {observed:?}"
    );
    assert!(
        net_sync_idx < net_flush_idx,
        "net_sync marker must run before net_flush marker (configure_set_order edge); \
         observed sequence: {observed:?}"
    );
}

// ---------------------------------------------------------------------------
// Update canonical ordering for the client-side modules: replication's
// apply runs before interpolation's ingest/apply.
//
// The full Update pipeline today:
//
//   net_apply_client (Update, set net_sync)
//   net_interp_ingest (Update, set net_interp)
//   net_interp_apply (Update, set net_interp)
//   rpc dispatch    (Update — RpcPlugin currently installs no system)
// ---------------------------------------------------------------------------

#[test]
fn all_plugins_update_marker_order_runs_replication_before_interpolation() {
    let fabric = LoopbackFabric::new();
    let mut app = App::new();

    let net = NetPlugin::new()
        .transport(TransportChoice::Loopback {
            fabric: fabric.clone(),
            local: addr(9150),
        })
        .same_thread();
    let rep = ReplicationPlugin::client(&net);
    let tracker = InterestTracker::new(InterestConfig::new(1000.0));

    app.add_plugins(AllPlugins {
        net,
        authority: Some(AuthorityPlugin::new()),
        interest: Some(InterestPlugin::new(tracker)),
        replication: Some(rep),
        interpolation: Some(InterpolationPlugin::new()),
        rpc: Some(RpcPlugin::client(&NetPlugin::new())),
    });

    let log = OrderingLog::default();
    app.add_resource(log.clone());

    fn peer_net_sync(log: ResMut<OrderingLog>) {
        log.0.lock().unwrap().push("net_sync");
    }
    fn peer_net_interp(log: ResMut<OrderingLog>) {
        log.0.lock().unwrap().push("net_interp");
    }
    app.schedule
        .add_system_to_set(Phase::Update, "net_sync", peer_net_sync);
    app.schedule
        .add_system_to_set(Phase::Update, "net_interp", peer_net_interp);

    log.clear();
    app.update();

    let observed = log.snapshot();
    let net_sync_idx = observed
        .iter()
        .position(|s| *s == "net_sync")
        .unwrap_or_else(|| {
            panic!("expected net_sync marker to fire; observed sequence: {observed:?}")
        });
    let net_interp_idx = observed
        .iter()
        .position(|s| *s == "net_interp")
        .unwrap_or_else(|| {
            panic!("expected net_interp marker to fire; observed sequence: {observed:?}")
        });

    assert!(
        net_sync_idx < net_interp_idx,
        "net_sync marker must run before net_interp marker (configure_set_order edge); \
         observed sequence: {observed:?}"
    );
}

#[test]
fn all_plugins_builds_with_every_module_enabled() {
    let fabric = LoopbackFabric::new();
    let mut app = App::new();

    let net = NetPlugin::new()
        .transport(TransportChoice::Loopback {
            fabric: fabric.clone(),
            local: addr(9200),
        })
        .same_thread();
    let rep = ReplicationPlugin::server(&net);
    let tracker = InterestTracker::new(InterestConfig::new(1000.0));

    app.add_plugins(AllPlugins {
        net,
        authority: Some(AuthorityPlugin::new()),
        interest: Some(InterestPlugin::new(tracker)),
        replication: Some(rep),
        interpolation: Some(InterpolationPlugin::new()),
        rpc: Some(RpcPlugin::server(&NetPlugin::new())),
    });

    // Ticking must not panic on any phase boundary, even with no
    // entities / no connections. This is a regression test for
    // "AllPlugins composes cleanly with the full module set."
    for _ in 0..3 {
        app.update();
    }
}

// ---------------------------------------------------------------------------
// Sanity: a client-side AllPlugins (Replication as client + interpolation
// + rpc client) also builds cleanly and ticks.
// ---------------------------------------------------------------------------

#[test]
fn all_plugins_client_side_builds_and_ticks() {
    let fabric = LoopbackFabric::new();
    let mut app = App::new();

    let net = NetPlugin::new()
        .transport(TransportChoice::Loopback {
            fabric: fabric.clone(),
            local: addr(9300),
        })
        .same_thread();
    let rep = ReplicationPlugin::client(&net);
    let tracker = InterestTracker::new(InterestConfig::new(1000.0));

    app.add_plugins(AllPlugins {
        net,
        authority: Some(AuthorityPlugin::new()),
        interest: Some(InterestPlugin::new(tracker)),
        replication: Some(rep),
        interpolation: Some(InterpolationPlugin::new()),
        rpc: Some(RpcPlugin::client(&NetPlugin::new())),
    });

    for _ in 0..3 {
        app.update();
    }
}
