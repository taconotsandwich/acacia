use acacia_app::LaunchValueError;
use acacia_project::play_plan::{PlayPlan, PlayPlanError};

use super::*;

fn manifest(plans: &str) -> ProjectManifest {
    ProjectManifest::from_toml(&format!(
        "[project]\nname = 'plans'\n[engine.packages]\nenabled = []\n{plans}"
    ))
    .unwrap()
}

/// The plan of these instances, each the body of its table.
fn resolved(instances: &[&str]) -> Result<ResolvedPlan, RunError> {
    let tables: String = instances
        .iter()
        .map(|body| format!("[[plans.versus.instance]]\n{body}\n"))
        .collect();
    resolve_plan(&manifest(&tables), "versus")
}

/// [`resolved`], for a plan that a run accepts.
pub(super) fn plan(instances: &[&str]) -> ResolvedPlan {
    resolved(instances).unwrap()
}

fn texts(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
    entries
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect()
}

#[test]
fn an_unknown_plan_is_refused_with_the_plans_there_are() {
    let two = manifest("[[plans.versus.instance]]\nname = 'a'\n[[plans.solo.instance]]\nname = 'a'\n");
    let error = resolve_plan(&two, "duel").unwrap_err();
    assert_eq!(
        error.to_string(),
        "the project has no plan 'duel'; its plans are: solo, versus"
    );
    let error = resolve_plan(&manifest(""), "duel").unwrap_err();
    assert_eq!(
        error.to_string(),
        "the project has no plan 'duel'; acacia.toml has no [plans]"
    );
}

#[test]
fn a_plan_that_does_not_resolve_is_refused_by_its_name() {
    let mut manifest = manifest("");
    manifest.plans.insert("empty".into(), PlayPlan::default());
    let error = resolve_plan(&manifest, "empty").unwrap_err();
    let RunError::Manifest(ManifestError::InvalidPlayPlan { plan, source }) = error else {
        panic!("{error}");
    };
    assert_eq!((plan.as_str(), *source), ("empty", PlayPlanError::NoInstances));
}

#[test]
fn an_instance_that_nothing_here_can_start_is_refused_by_its_name() {
    let server = "name = 'server'\nrole = 'server'";
    let error = resolved(&[server, "name = 'browser'\ntarget = 'web'"]).unwrap_err();
    assert!(
        matches!(&error, RunError::PlanWebInstance { instance } if instance == "browser"),
        "{error}"
    );
    let error = resolved(&[server, "name = 'bot'\nview = 'headless'"]).unwrap_err();
    assert!(
        matches!(&error, RunError::PlanHeadlessClient { instance } if instance == "bot"),
        "{error}"
    );
    let accepted = plan(&[server, "name = 'client'\nview = 'window'"]);
    let names: Vec<&str> = accepted.instances().iter().map(ResolvedInstance::name).collect();
    assert_eq!(names, ["server", "client"]);
}

#[test]
fn a_reference_to_a_session_value_is_refused_with_its_key() {
    let error = resolved(&[
        "name = 'server'\nrole = 'server'",
        "name = 'client'\nlaunch = { 'net.connect' = '{server:net.bound}', 'net.token' = '{session:token}' }",
    ])
    .unwrap_err();
    assert_eq!(
        error.to_string(),
        "instance 'client' refers to '{session:token}', and `acacia run --plan` has no session values; \
         write the value itself"
    );
}

#[test]
fn a_world_set_twice_is_refused_before_the_plan_is_built() {
    let launch = "launch = { 'world.startup' = 'assets/worlds/arena.acacia' }";
    let error = resolved(&[&format!(
        "name = 'client'\nworld = 'assets/worlds/arena.acacia'\n{launch}"
    )])
    .unwrap_err();
    assert!(
        matches!(&error, RunError::PlanWorldSetTwice { instance } if instance == "client"),
        "{error}"
    );
    plan(&[&format!("name = 'client'\n{launch}")]);
}

#[test]
fn launch_values_and_the_world_become_environment_variables() {
    let plan = plan(&[
        "name = 'server'\nrole = 'server'\nworld = 'assets/worlds/arena.acacia'\n\
         launch = { 'net.quic.identity' = 'dev' }",
    ]);
    let instance = &plan.instances()[0];
    let values = instance.launch_values(&Published::new(), &BTreeMap::new()).unwrap();
    assert_eq!(
        environment(instance, values).unwrap(),
        texts(&[
            ("ACACIA_INSTANCE_NAME", "server"),
            ("ACACIA_INSTANCE_VIEW", "headless"),
            ("ACACIA_NET_QUIC_IDENTITY", "dev"),
            ("ACACIA_WORLD_STARTUP", "assets/worlds/arena.acacia"),
        ])
    );
}

#[test]
fn a_key_that_is_no_launch_key_is_refused_with_the_name_of_its_instance() {
    let plan = plan(&["name = 'client'"]);
    let error = environment(&plan.instances()[0], texts(&[("Net", "secret")])).unwrap_err();
    let RunError::PlanLaunchKey { instance, source } = &error else {
        panic!("{error}");
    };
    assert_eq!(instance, "client");
    assert_eq!(source, &LaunchValueError::InvalidKey { key: "Net".into() });
    assert_eq!(error.to_string(), format!("instance 'client': {source}"));
}

#[test]
fn every_reference_without_a_value_is_missing_and_no_other() {
    let plan = plan(&[
        "name = 'server'\nrole = 'server'",
        "name = 'relay'",
        "name = 'client'\n\
         launch = { 'net.a' = '{server:net.one}{relay:net.one}', 'net.b' = '{server:net.two}/{server:net.one}' }",
    ]);
    let client = &plan.instances()[2];
    let reference = |instance: &str, key: &str| LaunchReference {
        source: ReferenceSource::Instance(instance.into()),
        key: key.into(),
    };
    let (missing, _) = missing_references(client, &Published::new());
    assert_eq!(
        missing,
        [
            reference("server", "net.one"),
            reference("relay", "net.one"),
            reference("server", "net.two")
        ]
    );

    let published = Published::from([("server".into(), texts(&[("net.one", "1")]))]);
    let (missing, values) = missing_references(client, &published);
    assert_eq!(missing, [reference("relay", "net.one"), reference("server", "net.two")]);
    assert_eq!((values["net.a"].as_str(), values["net.b"].as_str()), ("1", "/1"));
}

#[test]
fn each_role_of_a_plan_is_built_once() {
    let plan = plan(&[
        "name = 'client'\ncount = 2",
        "name = 'server'\nrole = 'server'",
        "name = 'spectator'",
    ]);
    let mut built = Vec::new();
    let launches = build_roles(&plan, |role| {
        built.push(role);
        Ok(PathBuf::from(if role.is_server() { "server" } else { "player" }))
    })
    .unwrap();
    assert_eq!(built, [RuntimeRole::Client, RuntimeRole::Server]);
    let executables: Vec<(&str, &str)> = launches
        .iter()
        .map(|launch| (launch.instance.name(), launch.executable.to_str().unwrap()))
        .collect();
    assert_eq!(
        executables,
        [
            ("client-1", "player"),
            ("client-2", "player"),
            ("server", "server"),
            ("spectator", "player"),
        ]
    );
}

#[test]
fn a_role_the_plan_does_not_use_is_not_built_and_a_failed_build_ends_the_run() {
    let plan = plan(&["name = 'server'\nrole = 'server'", "name = 'client'"]);
    let mut built = Vec::new();
    let error = build_roles(&plan, |role| {
        built.push(role);
        Err(RunError::Interrupted)
    })
    .err()
    .unwrap();
    assert!(matches!(error, RunError::Interrupted), "{error}");
    assert_eq!(built, [RuntimeRole::Server]);
}
