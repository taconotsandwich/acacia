use super::*;
use acacia_net::{NetworkClientOptions, NetworkListener, QuicLocalDevelopmentIdentity};

#[test]
fn a_quic_round_trip_takes_the_latency_of_its_client_twice() {
    let identity = QuicLocalDevelopmentIdentity::generate("localhost").unwrap();
    let mut server = peer(NetPlugin::new().same_thread(), LaunchValues::default());
    let endpoint = {
        let listener = NetworkListener::quic(addr(0), identity.server_identity());
        let session = server.0.world.resource::<NetSession>();
        session
            .start_server_with_options(
                NetworkServerOptions::new(vec![listener], authenticator()).unwrap(),
                START_TIMEOUT,
            )
            .expect("the server starts");
        session.bound_endpoints().remove(0)
    };
    let mut client = peer(
        NetPlugin::new().same_thread(),
        launch_values(&[("net.sim.latency", LATENCY)]),
    );
    let conn = client
        .0
        .world
        .resource::<NetSession>()
        .start_client_with_options(NetworkClientOptions {
            endpoint,
            quic_trust: identity.client_trust(),
            credentials: ticket().create_credentials(),
        })
        .expect("the client starts");

    let took = round_trip(&mut server, &mut client, conn);

    assert!(took >= LEAST, "{took:?}");
}
