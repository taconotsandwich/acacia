use super::*;

mod launch_values;
mod references;

const VERSUS: &str = r#"
[[instance]]
name = "server"
role = "server"
world = "worlds/arena.acacia"
essential = true
launch = { "net.listen" = "quic://127.0.0.1:0", "net.quic.identity" = "dev" }

[[instance]]
name = "client"
count = 2
launch = { "net.connect" = "{server:net.bound.quic}", "net.quic.trust" = "pin:{server:net.quic.pin}" }
"#;

fn parse_plan(toml: &str) -> PlayPlan {
    toml::from_str(toml).unwrap()
}

fn spec(name: &str) -> InstanceSpec {
    InstanceSpec {
        name: name.to_owned(),
        count: 1,
        role: RuntimeRole::Client,
        target: InstanceTarget::Native,
        world: None,
        view: None,
        essential: false,
        launch: BTreeMap::new(),
    }
}

fn server(name: &str) -> InstanceSpec {
    InstanceSpec {
        role: RuntimeRole::Server,
        ..spec(name)
    }
}

fn counted(name: &str, count: u16) -> InstanceSpec {
    InstanceSpec { count, ..spec(name) }
}

fn launching(name: &str, launch: &[(&str, &str)]) -> InstanceSpec {
    InstanceSpec {
        launch: text_map(launch),
        ..spec(name)
    }
}

fn text_map(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
    entries
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect()
}

fn plan(instances: impl IntoIterator<Item = InstanceSpec>) -> PlayPlan {
    PlayPlan {
        instances: instances.into_iter().collect(),
    }
}

fn resolve_one(spec: InstanceSpec) -> ResolvedInstance {
    let resolved = plan([spec]).resolve().unwrap();
    assert_eq!(resolved.instances().len(), 1);
    resolved.instances()[0].clone()
}

fn names(resolved: &ResolvedPlan) -> Vec<&str> {
    resolved.instances().iter().map(ResolvedInstance::name).collect()
}

#[test]
fn an_instance_needs_only_a_name() {
    let parsed = parse_plan("[[instance]]\nname = \"client\"\n");
    assert_eq!(parsed, plan([spec("client")]));

    let instance = resolve_one(parsed.instances[0].clone());
    assert_eq!(instance.name(), "client");
    assert_eq!(instance.role(), RuntimeRole::Client);
    assert_eq!(instance.target(), InstanceTarget::Native);
    assert_eq!(instance.world(), None);
    assert_eq!(instance.view(), InstanceView::Window);
    assert!(!instance.essential());
}

#[test]
fn every_field_parses_and_reaches_the_resolved_instance() {
    let parsed = parse_plan(
        r#"
[[instance]]
name = "viewer"
count = 1
role = "client"
target = "web"
world = "worlds/arena.acacia"
view = "headless"
essential = true
launch = { "game.mode" = "versus" }
"#,
    );
    assert_eq!(
        parsed,
        plan([InstanceSpec {
            target: InstanceTarget::Web,
            world: Some("worlds/arena.acacia".to_owned()),
            view: Some(InstanceView::Headless),
            essential: true,
            ..launching("viewer", &[("game.mode", "versus")])
        }])
    );

    let instance = resolve_one(parsed.instances[0].clone());
    assert_eq!(instance.target(), InstanceTarget::Web);
    assert_eq!(instance.world(), Some("worlds/arena.acacia"));
    assert_eq!(instance.view(), InstanceView::Headless);
    assert!(instance.essential());
}

#[test]
fn unknown_fields_and_values_are_refused() {
    for (toml, problem) in [
        ("order = 1\n", "unknown field `order`"),
        (
            "[[instance]]\nname = \"client\"\nafter = \"server\"\n",
            "unknown field `after`",
        ),
        ("[[instance]]\ncount = 2\n", "missing field `name`"),
        (
            "[[instance]]\nname = \"client\"\nrole = \"editor\"\n",
            "unknown variant `editor`",
        ),
        (
            "[[instance]]\nname = \"client\"\ntarget = \"android\"\n",
            "unknown variant `android`",
        ),
        (
            "[[instance]]\nname = \"client\"\nview = \"fullscreen\"\n",
            "unknown variant `fullscreen`",
        ),
        (
            "[[instance]]\nname = \"client\"\nlaunch = { port = 1 }\n",
            "expected a string",
        ),
    ] {
        let error = toml::from_str::<PlayPlan>(toml).unwrap_err().to_string();
        assert!(error.contains(problem), "{toml:?}: {error}");
    }
}

#[test]
fn a_plan_reads_back_equal_after_writing() {
    let every_field = InstanceSpec {
        count: 3,
        world: Some("worlds/arena.acacia".to_owned()),
        view: Some(InstanceView::Headless),
        essential: true,
        ..launching(
            "bot",
            &[("net.connect", "{server:net.bound.quic}"), ("game.note", "{{plain}}")],
        )
    };
    let web = InstanceSpec {
        target: InstanceTarget::Web,
        view: Some(InstanceView::Window),
        ..spec("viewer")
    };
    for written in [parse_plan(VERSUS), plan([server("server"), every_field, web])] {
        let toml = toml::to_string(&written).unwrap();
        assert_eq!(parse_plan(&toml), written, "{toml}");
    }
}

#[test]
fn writing_a_plan_leaves_defaults_out() {
    let written = toml::Value::try_from(plan([spec("client")])).unwrap();
    let expected: toml::Value = toml::from_str("[[instance]]\nname = \"client\"\n").unwrap();
    assert_eq!(written, expected);

    let written = toml::Value::try_from(parse_plan(VERSUS)).unwrap();
    let expected: toml::Value = toml::from_str(VERSUS).unwrap();
    assert_eq!(written, expected);
}

#[test]
fn names_are_lowercase_kebab_case_starting_with_a_letter() {
    for name in [
        "a",
        "client",
        "client-2",
        "red-team-bot",
        "p2p",
        "sessions",
        "session-1",
    ] {
        assert_eq!(validate_play_name(name), Ok(()), "{name:?}");
        assert_eq!(resolve_one(spec(name)).name(), name);
    }
    for name in [
        "", "Client", "1-client", "-client", "client-", "a--b", "a_b", "a b", "a:b", "über",
    ] {
        assert_eq!(
            plan([spec(name)]).resolve(),
            Err(PlayPlanError::InvalidInstanceName {
                name: name.to_owned(),
                source: PlayNameError::Malformed,
            }),
            "{name:?}"
        );
    }
}

#[test]
fn session_is_no_instance_name() {
    for count in [1, 2] {
        let error = plan([counted("session", count)]).resolve().unwrap_err();
        assert_eq!(
            error,
            PlayPlanError::InvalidInstanceName {
                name: "session".to_owned(),
                source: PlayNameError::Reserved,
            }
        );
        assert_eq!(
            error.to_string(),
            "the instance name 'session' is reserved for the supervisor's own values; choose another name"
        );
    }
}

#[test]
fn a_count_above_one_numbers_the_instances_in_place() {
    let resolved = plan([server("server"), counted("client", 3), spec("viewer")])
        .resolve()
        .unwrap();
    assert_eq!(
        names(&resolved),
        ["server", "client-1", "client-2", "client-3", "viewer"]
    );

    assert_eq!(resolve_one(counted("client", 1)).name(), "client");
}

#[test]
fn counted_instances_differ_only_by_name() {
    let resolved = plan([InstanceSpec {
        count: 2,
        world: Some("worlds/arena.acacia".to_owned()),
        essential: true,
        ..server("shard")
    }])
    .resolve()
    .unwrap();
    for instance in resolved.instances() {
        assert_eq!(instance.role(), RuntimeRole::Server);
        assert_eq!(instance.world(), Some("worlds/arena.acacia"));
        assert_eq!(instance.view(), InstanceView::Headless);
        assert!(instance.essential());
    }
}

#[test]
fn a_count_of_zero_is_refused() {
    assert_eq!(
        plan([counted("client", 0)]).resolve(),
        Err(PlayPlanError::ZeroCount {
            instance: "client".to_owned()
        })
    );
}

#[test]
fn a_plan_without_instances_is_refused() {
    assert_eq!(parse_plan("").resolve(), Err(PlayPlanError::NoInstances));
}

#[test]
fn final_names_are_unique() {
    for (instances, duplicate) in [
        (vec![spec("client"), server("client")], "client"),
        (vec![spec("client-2"), counted("client", 2)], "client-2"),
        (vec![counted("client", 2), counted("client", 3)], "client-1"),
    ] {
        assert_eq!(
            plan(instances).resolve(),
            Err(PlayPlanError::DuplicateInstance {
                instance: duplicate.to_owned()
            })
        );
    }
    let resolved = plan([spec("client"), counted("client", 2)]).resolve().unwrap();
    assert_eq!(names(&resolved), ["client", "client-1", "client-2"]);
}

#[test]
fn a_server_is_always_headless() {
    for view in [None, Some(InstanceView::Headless)] {
        let instance = resolve_one(InstanceSpec {
            view,
            ..server("server")
        });
        assert_eq!(instance.view(), InstanceView::Headless);
    }
    assert_eq!(
        plan([InstanceSpec {
            view: Some(InstanceView::Window),
            ..server("server")
        }])
        .resolve(),
        Err(PlayPlanError::WindowedServer {
            instance: "server".to_owned()
        })
    );
}

#[test]
fn a_client_has_a_window_unless_it_says_headless() {
    for (view, expected) in [
        (None, InstanceView::Window),
        (Some(InstanceView::Window), InstanceView::Window),
        (Some(InstanceView::Headless), InstanceView::Headless),
    ] {
        assert_eq!(resolve_one(InstanceSpec { view, ..spec("client") }).view(), expected);
    }
}

#[test]
fn the_web_target_needs_the_client_role() {
    assert_eq!(
        plan([InstanceSpec {
            target: InstanceTarget::Web,
            ..server("server")
        }])
        .resolve(),
        Err(PlayPlanError::WebServer {
            instance: "server".to_owned()
        })
    );
}

#[test]
fn a_world_path_stays_inside_the_project() {
    let with_world = |world: &str| InstanceSpec {
        world: Some(world.to_owned()),
        ..spec("client")
    };
    for world in ["worlds/arena.acacia", "./arena.acacia", "worlds/../arena.acacia"] {
        assert_eq!(resolve_one(with_world(world)).world(), Some(world));
    }
    for (world, reason) in [
        ("", "path must not be empty"),
        ("/worlds/arena.acacia", "path must be project-relative"),
        ("\\worlds\\arena.acacia", "path must be project-relative"),
        ("C:/worlds/arena.acacia", "path must be project-relative"),
        ("../arena.acacia", "path must stay inside the project root"),
        ("worlds\\..\\..\\arena.acacia", "path must stay inside the project root"),
    ] {
        assert_eq!(
            plan([with_world(world)]).resolve(),
            Err(PlayPlanError::InvalidWorldPath {
                instance: "client".to_owned(),
                world: world.to_owned(),
                reason,
            }),
            "{world:?}"
        );
    }
}
