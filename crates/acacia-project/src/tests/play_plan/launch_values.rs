//! The launch values of a resolved instance, before and after what they
//! refer to is published.

use super::*;

type Published = BTreeMap<String, BTreeMap<String, String>>;

fn publish(published: &mut Published, instance: &str, key: &str, value: &str) {
    published
        .entry(instance.to_owned())
        .or_default()
        .insert(key.to_owned(), value.to_owned());
}

fn from_instance(instance: &str, key: &str) -> LaunchReference {
    LaunchReference {
        source: ReferenceSource::Instance(instance.to_owned()),
        key: key.to_owned(),
    }
}

/// The value `text` becomes once a server published `port` and `pin` and the
/// supervisor knows `id`.
fn filled(text: &str) -> String {
    let mut published = Published::new();
    publish(&mut published, "server", "port", "4000");
    publish(&mut published, "server", "pin", "{raw}");
    let resolved = plan([launching("client", &[("game.value", text)]), spec("server")])
        .resolve()
        .unwrap();
    resolved.instances()[0]
        .launch_values(&published, &text_map(&[("id", "s1")]))
        .unwrap()
        .remove("game.value")
        .unwrap()
}

#[test]
fn every_instance_gets_its_name_and_view() {
    let resolved = plan([server("server"), counted("client", 2)]).resolve().unwrap();
    let values: Vec<_> = resolved
        .instances()
        .iter()
        .map(|instance| instance.launch_values(&Published::new(), &BTreeMap::new()).unwrap())
        .collect();
    assert_eq!(
        values,
        [
            text_map(&[("instance.name", "server"), ("instance.view", "headless")]),
            text_map(&[("instance.name", "client-1"), ("instance.view", "window")]),
            text_map(&[("instance.name", "client-2"), ("instance.view", "window")]),
        ]
    );
}

#[test]
fn text_mixes_literal_parts_and_references() {
    for (text, value) in [
        ("", ""),
        ("plain: text", "plain: text"),
        ("{server:port}", "4000"),
        ("quic://host:{server:port}/{session:id}?x", "quic://host:4000/s1?x"),
        ("{server:port}{session:id}", "4000s1"),
    ] {
        assert_eq!(filled(text), value, "{text:?}");
    }
}

#[test]
fn doubled_braces_are_literal() {
    for (text, value) in [
        ("{{}}", "{}"),
        ("{{server:port}}", "{server:port}"),
        ("{{{server:port}}}", "{4000}"),
        ("a}}b{{c", "a}b{c"),
    ] {
        assert_eq!(filled(text), value, "{text:?}");
    }
}

#[test]
fn a_published_value_is_not_parsed_again() {
    assert_eq!(filled("pin:{server:pin}"), "pin:{raw}");
}

#[test]
fn a_reference_key_runs_from_the_first_colon() {
    let resolved = plan([launching("client", &[("game.a", "{server:b:c}")]), spec("server")])
        .resolve()
        .unwrap();
    assert_eq!(
        resolved.instances()[0].launch_values(&Published::new(), &BTreeMap::new()),
        Err(from_instance("server", "b:c"))
    );
}

#[test]
fn an_instance_waits_for_its_first_missing_reference() {
    let resolved = plan([
        launching(
            "client",
            &[("game.a", "{session:id}:{server:port}"), ("game.b", "{relay:port}")],
        ),
        spec("server"),
        spec("relay"),
    ])
    .resolve()
    .unwrap();
    let client = &resolved.instances()[0];
    let mut published = Published::new();
    let mut session = BTreeMap::new();
    assert_eq!(
        client.launch_values(&published, &session),
        Err(LaunchReference {
            source: ReferenceSource::Session,
            key: "id".to_owned(),
        })
    );

    session.insert("id".to_owned(), "s1".to_owned());
    assert_eq!(
        client.launch_values(&published, &session),
        Err(from_instance("server", "port"))
    );

    publish(&mut published, "server", "host", "localhost");
    publish(&mut published, "relay", "port", "5000");
    assert_eq!(
        client.launch_values(&published, &session),
        Err(from_instance("server", "port"))
    );

    publish(&mut published, "server", "port", "4000");
    assert_eq!(
        client.launch_values(&published, &session),
        Ok(text_map(&[
            ("game.a", "s1:4000"),
            ("game.b", "5000"),
            ("instance.name", "client"),
            ("instance.view", "window"),
        ]))
    );
}

#[test]
fn the_versus_plan_starts_the_server_and_then_both_clients() {
    let resolved = parse_plan(VERSUS).resolve().unwrap();
    assert_eq!(names(&resolved), ["server", "client-1", "client-2"]);
    let [server, clients @ ..] = resolved.instances() else {
        panic!("the plan has no server");
    };
    let session = BTreeMap::new();
    let mut published = Published::new();

    assert_eq!(server.role(), RuntimeRole::Server);
    assert_eq!(server.world(), Some("worlds/arena.acacia"));
    assert!(server.essential());
    assert_eq!(
        server.launch_values(&published, &session),
        Ok(text_map(&[
            ("instance.name", "server"),
            ("instance.view", "headless"),
            ("net.listen", "quic://127.0.0.1:0"),
            ("net.quic.identity", "dev"),
        ]))
    );

    for client in clients {
        assert_eq!(client.role(), RuntimeRole::Client);
        assert!(!client.essential());
        assert_eq!(
            client.launch_values(&published, &session),
            Err(from_instance("server", "net.bound.quic"))
        );
    }

    publish(&mut published, "server", "net.bound.quic", "quic://127.0.0.1:4000");
    for client in clients {
        assert_eq!(
            client.launch_values(&published, &session),
            Err(from_instance("server", "net.quic.pin"))
        );
    }

    publish(&mut published, "server", "net.quic.pin", "c0ffee");
    for client in clients {
        assert_eq!(
            client.launch_values(&published, &session),
            Ok(text_map(&[
                ("instance.name", client.name()),
                ("instance.view", "window"),
                ("net.connect", "quic://127.0.0.1:4000"),
                ("net.quic.trust", "pin:c0ffee"),
            ]))
        );
    }
}
