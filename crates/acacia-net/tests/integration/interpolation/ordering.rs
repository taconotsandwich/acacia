//! Replication applies a snapshot before interpolation reads it.

use acacia_ecs::{Phase, ResMut};
use acacia_net::AllPlugins;
use acacia_net::authority::AuthorityPlugin;
use acacia_net::interest::{InterestConfig, InterestPlugin, InterestTracker};
use acacia_net::rpc::RpcPlugin;

use super::*;
use crate::schedule_ordering::OrderingLog;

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
    app.schedule.add_system_to_set(Phase::Update, "net_sync", peer_net_sync);
    app.schedule
        .add_system_to_set(Phase::Update, "net_interp", peer_net_interp);

    log.clear();
    app.update();

    let observed = log.snapshot();
    let net_sync_idx = observed
        .iter()
        .position(|s| *s == "net_sync")
        .unwrap_or_else(|| panic!("expected net_sync marker to fire; observed sequence: {observed:?}"));
    let net_interp_idx = observed
        .iter()
        .position(|s| *s == "net_interp")
        .unwrap_or_else(|| panic!("expected net_interp marker to fire; observed sequence: {observed:?}"));

    assert!(
        net_sync_idx < net_interp_idx,
        "net_sync marker must run before net_interp marker (configure_set_order edge); \
         observed sequence: {observed:?}"
    );
}
