use acacia_app::App;
use acacia_inspection::{InspectionRegistry, InspectionRequest, PlaySessionId};

use super::*;
use crate::NetPlugin;

#[test]
fn inspection_preserves_each_session_role() {
    for (role, snapshot) in [
        (SessionRole::Offline, NetSessionRoleSnapshot::Offline),
        (SessionRole::Client, NetSessionRoleSnapshot::Client),
        (SessionRole::Server, NetSessionRoleSnapshot::Server),
        (SessionRole::Host, NetSessionRoleSnapshot::Host),
    ] {
        assert_eq!(NetSessionRoleSnapshot::from(role), snapshot);
    }
}

#[test]
fn registered_net_provider_snapshots_session_prediction_and_validation_stats() {
    let mut app = App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    app.add_plugin(NetPlugin::new());
    let registry = InspectionRegistry::from_world(&app.world);
    assert!(registry.domains().contains(&NET_INSPECTION_DOMAIN));

    #[cfg(feature = "prediction")]
    app.add_resource(crate::prediction::PredictionStats {
        inputs_produced: 11,
        inputs_sent: 10,
        reconciliations: 2,
        ..Default::default()
    });
    #[cfg(feature = "authority")]
    app.add_resource(crate::authority::ValidationStats {
        passes: 7,
        clamped: 3,
        rejected: 1,
        ..Default::default()
    });

    let session = PlaySessionId::fresh();
    let reply = registry
        .answer_capture(
            Some(session),
            4,
            InspectionRequest {
                session,
                domain: NET_INSPECTION_DOMAIN.to_owned(),
                query: Vec::new(),
            },
            &app.world,
        )
        .expect("net capture succeeds");
    let snapshot = decode_net_inspection(&reply.records[0].payload).unwrap();
    assert!(snapshot.has_session);
    assert_eq!(snapshot.session_role, NetSessionRoleSnapshot::Offline);
    assert_eq!(snapshot.session_state, NetSessionStateSnapshot::Stopped);
    assert!(snapshot.stats.is_some());

    #[cfg(feature = "prediction")]
    {
        let pred = snapshot.prediction.as_ref().expect("prediction stats present");
        assert_eq!(pred.inputs_produced, 11);
        assert_eq!(pred.inputs_sent, 10);
        assert_eq!(pred.reconciliations, 2);
    }
    #[cfg(feature = "authority")]
    {
        let val = snapshot.validation.as_ref().expect("validation stats present");
        assert_eq!(val.passes, 7);
        assert_eq!(val.clamped, 3);
        assert_eq!(val.rejected, 1);
    }
}
