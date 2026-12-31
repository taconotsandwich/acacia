use super::*;
use crate::{TestCommand, TestInstanceEvent, TestInstanceRole, TestInstanceSpec, TestStatus};
use acacia_script_host::runners::{run_native_fixed_update, run_native_update};
use std::time::Duration;

fn published(name: &str, key: &str, value: &str) -> TestInstanceEvent {
    TestInstanceEvent::Published {
        name: name.into(),
        key: key.into(),
        value: value.into(),
    }
}

fn stopped(name: &str) -> TestInstanceEvent {
    TestInstanceEvent::Stopped { name: name.into() }
}

#[test]
fn a_spawned_instance_is_asked_of_the_runner_and_a_running_name_is_refused() {
    let mut context = TestContext::default();
    let mut spec = TestInstanceSpec::server("server");
    spec.launch_values
        .insert("net.listen".into(), "quic://127.0.0.1:0".into());
    let line = line!() + 1;
    let server = context.spawn_instance(spec.clone()).unwrap();
    assert_eq!((server.name(), server.role()), ("server", TestInstanceRole::Server));
    assert_eq!(
        context.drain_commands(),
        [TestCommand::SpawnInstance {
            spec,
            source: Some(SourceLocation {
                file: file!().into(),
                line,
            }),
        }]
    );

    let error = context
        .spawn_instance(TestInstanceSpec::client("server"))
        .err()
        .unwrap();
    assert_eq!(error.kind, FailureKind::Script);
    assert_eq!(
        error.message,
        "the instance 'server' is running; stop it before another one takes its name"
    );
    assert!(context.drain_commands().is_empty());
    assert_eq!(server.role(), TestInstanceRole::Server);
    assert!(context.get_instance("client").is_none());
    assert_eq!(context.get_instance("server").unwrap().name(), "server");
}

#[test]
fn a_wait_asks_once_for_a_value_the_instance_has_not_published() {
    let mut context = TestContext::default();
    let server = context.spawn_instance(TestInstanceSpec::server("server")).unwrap();
    context.drain_commands();
    assert_eq!(server.get_launch_value("net.bound.quic"), None);
    assert!(context.instances_settled());

    let line = line!() + 1;
    let step = server.wait_launch_value("net.bound.quic", Duration::from_millis(1500));
    assert_eq!(step, TestStep::WaitInstance);
    assert!(!context.instances_settled());
    assert_eq!(
        context.drain_commands(),
        [TestCommand::AwaitLaunchValue {
            name: "server".into(),
            key: "net.bound.quic".into(),
            timeout_ms: 1500,
            source: Some(SourceLocation {
                file: file!().into(),
                line,
            }),
        }]
    );

    context.deliver_instances(vec![published("server", "net.quic.pin", "abc")]);
    assert!(!context.instances_settled());
    context.deliver_instances(vec![
        published("other", "net.bound.quic", "quic://127.0.0.1:1"),
        published("server", "net.bound.quic", "quic://127.0.0.1:7777"),
    ]);
    assert!(context.instances_settled());
    assert_eq!(
        server.get_launch_value("net.bound.quic").as_deref(),
        Some("quic://127.0.0.1:7777")
    );
    assert_eq!(server.get_launch_value("net.quic.pin").as_deref(), Some("abc"));

    assert_eq!(
        server.wait_launch_value("net.bound.quic", Duration::MAX),
        TestStep::WaitInstance
    );
    assert!(context.instances_settled());
    assert!(context.drain_commands().is_empty());

    server.wait_launch_value("late", Duration::MAX);
    assert!(matches!(
        context.drain_commands().as_slice(),
        [TestCommand::AwaitLaunchValue { key, timeout_ms: u64::MAX, .. }] if key == "late"
    ));
}

#[test]
fn a_stopped_instance_frees_its_name_at_once_and_is_waited_for() {
    let mut context = TestContext::default();
    let client = context.spawn_instance(TestInstanceSpec::client("client")).unwrap();
    context.deliver_instances(vec![published("client", "duel.welcome", "1")]);
    context.drain_commands();

    assert_eq!(client.stop(), TestStep::WaitInstance);
    assert!(!context.instances_settled());
    assert_eq!(
        context.drain_commands(),
        [TestCommand::StopInstance { name: "client".into() }]
    );
    context.deliver_instances(vec![stopped("client")]);
    assert!(context.instances_settled());
    assert_eq!(client.get_launch_value("duel.welcome").as_deref(), Some("1"));

    assert_eq!(client.stop(), TestStep::WaitInstance);
    assert!(context.instances_settled());
    assert!(context.drain_commands().is_empty());

    let client = context.spawn_instance(TestInstanceSpec::client("client")).unwrap();
    assert_eq!(client.stop(), TestStep::WaitInstance);
    let again = context.spawn_instance(TestInstanceSpec::server("client")).unwrap();
    assert_eq!(again.role(), TestInstanceRole::Server);
    assert_eq!(again.get_launch_value("duel.welcome"), None);
    assert_eq!(context.drain_commands().len(), 3);
    assert!(
        !context.instances_settled(),
        "the game that had the name is not gone yet"
    );
    context.deliver_instances(vec![stopped("client")]);
    assert!(context.instances_settled());
    let error = context
        .spawn_instance(TestInstanceSpec::client("client"))
        .err()
        .unwrap();
    assert!(
        error.message.contains("'client' is running"),
        "the end was of the game before it"
    );
}

#[test]
fn a_game_of_the_plan_is_known_once_the_runner_names_it_and_keeps_its_lines() {
    let mut context = TestContext::default();
    assert!(context.get_instance("server").is_none());
    context.deliver_instances(vec![
        TestInstanceEvent::Line {
            name: "server".into(),
            text: "too early to be kept".into(),
        },
        TestInstanceEvent::Started {
            name: "server".into(),
            role: TestInstanceRole::Server,
        },
        TestInstanceEvent::Line {
            name: "server".into(),
            text: "listening".into(),
        },
        published("server", "net.bound.quic", "quic://127.0.0.1:9"),
        TestInstanceEvent::Started {
            name: "server".into(),
            role: TestInstanceRole::Client,
        },
        TestInstanceEvent::Line {
            name: "server".into(),
            text: "one joined".into(),
        },
    ]);
    let server = context.get_instance("server").unwrap();
    assert_eq!(server.role(), TestInstanceRole::Server);
    assert_eq!(server.logs(), ["listening", "one joined"]);
    assert_eq!(
        server.get_launch_value("net.bound.quic").as_deref(),
        Some("quic://127.0.0.1:9")
    );
    let error = context
        .spawn_instance(TestInstanceSpec::client("server"))
        .err()
        .unwrap();
    assert!(error.message.contains("'server' is running"));
    assert!(context.drain_commands().is_empty());
}

#[derive(Default)]
struct InstanceCase {
    step: u8,
    server: Option<TestInstance>,
}
impl ScriptTest for InstanceCase {
    fn resume(&mut self, _: &mut ScriptCtx<'_>, test: &mut TestContext) -> Result<TestStep, TestFailure> {
        self.step += 1;
        match self.step {
            1 => {
                let server = self
                    .server
                    .insert(test.spawn_instance(TestInstanceSpec::server("server"))?);
                Ok(server.wait_launch_value("net.bound.quic", Duration::from_secs(5)))
            }
            2 => {
                assert_eq!(test.phase(), TestPhase::Update);
                let server = self.server.as_ref().unwrap();
                test.observe("bound", server.get_launch_value("net.bound.quic").unwrap_or_default())?;
                Ok(server.stop())
            }
            _ => {
                test.observe("stopped", true)?;
                Ok(TestStep::Complete)
            }
        }
    }
}

#[linkme::distributed_slice(TEST_REGISTRATIONS)]
static INSTANCE: fn() -> TestRegistration = || {
    let mut descriptor = registration().descriptor;
    descriptor.id = "instances::wait".into();
    TestRegistration {
        descriptor,
        create: || Box::<InstanceCase>::default(),
    }
};

#[test]
fn a_case_that_waits_for_an_instance_goes_on_in_update_once_the_runner_answered() {
    let (mut world, registry, entity) = execution::setup("instances::wait");
    run_native_update(&mut world, &registry);
    assert_eq!(drain_commands().len(), 2);
    for _ in 0..3 {
        run_native_update(&mut world, &registry);
        run_native_fixed_update(&mut world, &registry);
    }
    assert!(drain_commands().is_empty(), "nothing was published, so the body waits");
    assert_eq!(snapshot().unwrap().status, TestStatus::Running);

    deliver_instances(vec![published("server", "net.bound.quic", "quic://127.0.0.1:7")]);
    run_native_fixed_update(&mut world, &registry);
    assert!(drain_commands().is_empty(), "an instance wait ends in Update only");
    run_native_update(&mut world, &registry);
    assert_eq!(
        drain_commands(),
        [
            TestCommand::Observe {
                name: "bound".into(),
                value: "quic://127.0.0.1:7".into(),
            },
            TestCommand::StopInstance { name: "server".into() },
        ]
    );
    run_native_update(&mut world, &registry);
    assert_eq!(snapshot().unwrap().status, TestStatus::Running);

    deliver_instances(vec![stopped("server")]);
    run_native_update(&mut world, &registry);
    assert_eq!(snapshot().unwrap().status, TestStatus::Passed);
    assert_eq!(drain_commands().len(), 1);
    world.despawn(entity);
    clear().unwrap();
    deliver_instances(vec![stopped("server")]);
}
