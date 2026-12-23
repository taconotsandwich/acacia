//! What a launch map may say, and which instances its references may name.

use super::*;

fn launch_text_error(text: &str) -> LaunchTextError {
    match plan([launching("client", &[("net.connect", text)]), spec("server")]).resolve() {
        Err(PlayPlanError::InvalidLaunchText { instance, key, source }) => {
            assert_eq!((instance.as_str(), key.as_str()), ("client", "net.connect"));
            source
        }
        other => panic!("{text:?} gave {other:?}"),
    }
}

fn cycle_members(instances: impl IntoIterator<Item = InstanceSpec>) -> Vec<String> {
    match plan(instances).resolve() {
        Err(PlayPlanError::ReferenceCycle { members }) => members,
        other => panic!("expected a cycle, got {other:?}"),
    }
}

#[test]
fn unbalanced_braces_are_refused() {
    for text in ["{", "a{server:key", "{server:{key}", "{{{server:key", "{server:{{key}}"] {
        assert_eq!(launch_text_error(text), LaunchTextError::UnclosedBrace, "{text:?}");
    }
    for text in ["}", "key}", "{server:key}}", "}}}"] {
        assert_eq!(launch_text_error(text), LaunchTextError::UnopenedBrace, "{text:?}");
    }
    assert_eq!(
        LaunchTextError::UnclosedBrace.to_string(),
        "a '{' is never closed; close the reference with '}', or write '{{' for a literal brace"
    );
    assert_eq!(
        LaunchTextError::UnopenedBrace.to_string(),
        "a '}' closes no reference; write '}}' for a literal brace"
    );
}

#[test]
fn a_reference_needs_both_parts_and_a_colon() {
    for reference in ["", "server", "session"] {
        assert_eq!(
            launch_text_error(&format!("{{{reference}}}")),
            LaunchTextError::MissingColon {
                reference: reference.to_owned()
            }
        );
    }
    for reference in [":", ":key", "server:", "session:"] {
        assert_eq!(
            launch_text_error(&format!("{{{reference}}}")),
            LaunchTextError::EmptyPart {
                reference: reference.to_owned()
            }
        );
    }
    assert_eq!(
        launch_text_error("{server}").to_string(),
        "the reference '{server}' has no ':'; write '{<instance>:<key>}' or '{session:<key>}'"
    );
    assert_eq!(
        launch_text_error("{server:}").to_string(),
        "the reference '{server:}' needs an instance or 'session' before its ':' and a key after it"
    );
}

#[test]
fn a_launch_key_follows_the_rule_of_every_launch_key() {
    for key in ["", "port", "instance", "instance.", "Net.Listen", "net.listen_addr"] {
        assert_eq!(
            plan([launching("client", &[("net.connect", "a"), (key, "{")])]).resolve(),
            Err(PlayPlanError::InvalidLaunchKey {
                instance: "client".to_owned(),
                source: LaunchValueError::InvalidKey { key: key.to_owned() },
            })
        );
    }
}

#[test]
fn a_wrong_launch_key_is_named_with_its_instance_and_no_value() {
    let error = plan([spec("server"), launching("client", &[("port", "s3cret-value")])])
        .resolve()
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "instance 'client': launch key \"port\" is not valid: a key is two or more segments joined by `.`, each one \
         or more ASCII lowercase letters or digits, such as `net.listen`"
    );
}

#[test]
fn launch_keys_starting_with_instance_are_reserved() {
    for key in ["instance.name", "instance.view", "instance.color"] {
        assert_eq!(
            plan([launching("client", &[(key, "value")])]).resolve(),
            Err(PlayPlanError::ReservedLaunchKey {
                instance: "client".to_owned(),
                key: key.to_owned(),
            })
        );
    }
    for key in ["instances.max", "game.instance.name"] {
        assert!(
            plan([launching("client", &[(key, "value")])]).resolve().is_ok(),
            "{key:?}"
        );
    }
}

#[test]
fn a_reference_names_an_instance_that_exists() {
    let error = plan([
        launching("server", &[("game.a", "{client:key}")]),
        counted("client", 2),
        spec("viewer"),
    ])
    .resolve()
    .unwrap_err();
    assert_eq!(
        error,
        PlayPlanError::UnknownInstance {
            instance: "server".to_owned(),
            key: "game.a".to_owned(),
            referenced: "client".to_owned(),
            existing: ["server", "client-1", "client-2", "viewer"].map(str::to_owned).to_vec(),
        }
    );
    assert_eq!(
        error.to_string(),
        "the launch value 'game.a' of instance 'server' refers to 'client', which is no instance of the plan; \
         refer to one of: server, client-1, client-2, viewer"
    );

    let error = plan([InstanceSpec {
        count: 2,
        ..launching("client", &[("game.a", "{session:key}{host:key}")])
    }])
    .resolve()
    .unwrap_err();
    assert_eq!(
        error,
        PlayPlanError::UnknownInstance {
            instance: "client-1".to_owned(),
            key: "game.a".to_owned(),
            referenced: "host".to_owned(),
            existing: ["client-1", "client-2"].map(str::to_owned).to_vec(),
        }
    );
}

#[test]
fn an_instance_does_not_refer_to_itself() {
    assert_eq!(
        plan([launching("server", &[("game.a", "x"), ("game.b", "{server:key}")])]).resolve(),
        Err(PlayPlanError::SelfReference {
            instance: "server".to_owned(),
            key: "game.b".to_owned(),
        })
    );
    assert_eq!(
        plan([InstanceSpec {
            count: 3,
            ..launching("client", &[("game.a", "{client-2:key}")])
        }])
        .resolve(),
        Err(PlayPlanError::SelfReference {
            instance: "client-2".to_owned(),
            key: "game.a".to_owned(),
        })
    );
}

#[test]
fn a_reference_cycle_names_its_members_in_reference_order() {
    assert_eq!(
        cycle_members([
            launching("a", &[("game.k", "{c:key}")]),
            launching("b", &[("game.k", "{a:key}")]),
            launching("c", &[("game.k", "{b:key}")]),
        ]),
        ["a", "c", "b"]
    );
    assert_eq!(
        PlayPlanError::ReferenceCycle {
            members: ["a", "c", "b"].map(str::to_owned).to_vec()
        }
        .to_string(),
        "no instance of a reference cycle can start first: a, c, b; each refers to the next and the last \
         to the first, so remove one of these references"
    );
}

#[test]
fn a_reference_cycle_leaves_out_the_instances_around_it() {
    assert_eq!(
        cycle_members([
            launching("viewer", &[("game.k", "{relay:key}")]),
            spec("server"),
            launching("relay", &[("game.k", "{server:key}{lobby:key}")]),
            launching("lobby", &[("game.j", "{server:key}"), ("game.k", "{relay-host:key}")]),
            launching("relay-host", &[("game.k", "{lobby:key}")]),
        ]),
        ["lobby", "relay-host"]
    );
}

#[test]
fn a_counted_instance_can_close_a_cycle() {
    assert_eq!(
        cycle_members([
            launching("server", &[("game.k", "{client-2:key}")]),
            InstanceSpec {
                count: 2,
                ..launching("client", &[("game.k", "{server:key}")])
            },
        ]),
        ["server", "client-2"]
    );
}

#[test]
fn references_that_share_an_instance_make_no_cycle() {
    let resolved = plan([
        launching("viewer", &[("game.k", "{relay:key}{server:key}")]),
        launching("relay", &[("game.k", "{server:key}")]),
        spec("server"),
    ])
    .resolve()
    .unwrap();
    assert_eq!(names(&resolved), ["viewer", "relay", "server"]);
}
