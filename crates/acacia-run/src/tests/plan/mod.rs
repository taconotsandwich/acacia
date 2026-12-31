use std::path::Path;

use acacia_app::LaunchValueError;
use acacia_build::{BuildProfile, EnvOverrides, TargetPlatform};
use acacia_project::play_plan::{PlayPlan, PlayPlanError};

use super::{
    companions::{CompanionPlan, GameBuilds},
    *,
};
use crate::run::{GameSource, tests::page_launch_values};

fn manifest(plans: &str) -> ProjectManifest {
    ProjectManifest::from_toml(&format!("[project]\n[engine.packages]\nenabled = []\n{plans}")).unwrap()
}

/// A project whose plan `versus` has these instances, each the body of its
/// table.
fn versus(instances: &[&str]) -> ProjectManifest {
    let tables: String = instances
        .iter()
        .map(|body| format!("[[plans.versus.instance]]\n{body}\n"))
        .collect();
    manifest(&tables)
}

/// The plan of these instances, each the body of its table.
fn resolved(instances: &[&str]) -> Result<ResolvedPlan, RunError> {
    resolve_plan(&versus(instances), "versus")
}

/// The plan of these instances for a caller that runs the game of `replaced`.
pub(super) fn companions(instances: &[&str], replaced: &str) -> Result<CompanionPlan, RunError> {
    CompanionPlan::resolve(&versus(instances), "versus", replaced)
}

/// [`resolved`], for a plan that a run accepts.
pub(super) fn plan(instances: &[&str]) -> ResolvedPlan {
    resolved(instances).unwrap()
}

/// The builds of a run of the project at `project` on this host.
pub(super) fn builds(project: &Path) -> GameBuilds {
    GameBuilds::new(
        project,
        BuildProfile::Dev,
        TargetPlatform::detect_host(),
        EnvOverrides::default(),
    )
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
        "the project has no plan 'duel'; the project manifest has no [plans]"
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
fn a_client_runs_with_either_view_on_every_target() {
    let accepted = plan(&[
        "name = 'server'\nrole = 'server'",
        "name = 'client'\nview = 'window'",
        "name = 'bot'\nview = 'headless'",
        "name = 'browser'\ntarget = 'web'",
        "name = 'page'\ntarget = 'web'\nview = 'headless'",
    ]);
    let names: Vec<&str> = accepted.instances().iter().map(ResolvedInstance::name).collect();
    assert_eq!(names, ["server", "client", "bot", "browser", "page"]);
}

#[test]
fn the_headless_browser_is_looked_for_only_by_a_plan_with_a_headless_page() {
    let without = plan(&[
        "name = 'server'\nrole = 'server'",
        "name = 'client'",
        "name = 'browser'\ntarget = 'web'",
    ]);
    let browser = headless_browser(&without, || panic!("no page of the plan is headless")).unwrap();
    assert_eq!(browser, None);

    let with = plan(&[
        "name = 'browser'\ntarget = 'web'",
        "name = 'bot'\ntarget = 'web'\nview = 'headless'",
    ]);
    let browser = headless_browser(&with, || Ok("chrome".into())).unwrap();
    assert_eq!(browser, Some("chrome".into()));
    let missing = || {
        Err(HeadlessBrowserError::Close {
            failures: vec!["no browser".into()],
        })
    };
    let error = headless_browser(&with, missing).unwrap_err();
    assert!(matches!(error, RunError::HeadlessBrowser(_)), "{error:?}");
    assert_eq!(error.to_string(), "no browser");
}

#[test]
fn an_essential_web_instance_is_refused_by_its_name() {
    for view in ["window", "headless"] {
        let browser = format!("name = 'browser'\ntarget = 'web'\nview = '{view}'\nessential = true");
        let error = resolved(&["name = 'client'\nessential = true", &browser]).unwrap_err();
        assert_eq!(
            error.to_string(),
            "instance 'browser' is essential and runs on the web, where `acacia` cannot see that a page in a window \
             was closed; remove `essential`"
        );
    }
}

#[test]
fn a_web_instance_that_names_its_world_is_refused_with_the_setting() {
    for (setting, named) in [
        ("world = 'assets/worlds/arena.acacia'", "`world`"),
        (
            "launch = { 'world.startup' = 'assets/worlds/arena.acacia' }",
            "the launch value 'world.startup'",
        ),
    ] {
        let error = resolved(&[&format!("name = 'browser'\ntarget = 'web'\n{setting}")]).unwrap_err();
        assert_eq!(
            error.to_string(),
            format!(
                "instance 'browser' sets {named}, and a web build always starts in the world it was built with; \
                 remove it"
            )
        );
    }
}

#[test]
fn any_instance_may_refer_to_what_a_web_instance_publishes() {
    let browser = "name = 'browser'\ntarget = 'web'\ncount = 2";
    let launch = "launch = { 'game.peers' = '{server:game.id}{browser-2:game.id}' }";
    for target in ["native", "web"] {
        let client = format!("name = 'client'\ntarget = '{target}'\n{launch}");
        plan(&["name = 'server'\nrole = 'server'", browser, &client]);
    }
}

#[test]
fn the_origin_of_the_pages_is_the_only_session_value() {
    let server =
        |key: &str| format!("name = 'server'\nrole = 'server'\nlaunch = {{ 'net.ws.origins' = '{{session:{key}}}' }}");
    let browser = "name = 'browser'\ntarget = 'web'\nlaunch = { 'net.connect' = '{server:net.bound.ws}' }";
    plan(&[&server("web.origin"), browser]);
    for (key, instances) in [
        ("token", vec![server("token"), browser.to_owned()]),
        ("web.origin", vec![server("web.origin"), "name = 'client'".to_owned()]),
    ] {
        let instances: Vec<&str> = instances.iter().map(String::as_str).collect();
        assert_eq!(
            resolved(&instances).unwrap_err().to_string(),
            format!(
                "instance 'server' refers to '{{session:{key}}}', which this plan has no value for; \
                 the only session value is '{{session:web.origin}}', in a plan with a web instance"
            )
        );
    }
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
    let values = instance.launch_values(&Published::new(), &Session::new()).unwrap();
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
fn launch_values_become_the_query_of_a_page() {
    let plan = plan(&["name = 'browser'\ntarget = 'web'\nlaunch = { 'game.text' = 'a=b&c d+e%20\u{e9}' }"]);
    let instance = &plan.instances()[0];
    let values = instance.launch_values(&Published::new(), &Session::new()).unwrap();
    let query = page_query(instance, values).unwrap();
    assert_eq!(
        page_launch_values(&query),
        texts(&[
            ("game.text", "a=b&c d+e%20\u{e9}"),
            ("instance.name", "browser"),
            ("instance.view", "window"),
        ])
    );
}

#[test]
fn a_key_that_is_no_launch_key_is_refused_with_the_name_of_its_instance() {
    let plan = plan(&["name = 'client'"]);
    let client = &plan.instances()[0];
    let values = || texts(&[("Net", "secret")]);
    for error in [
        environment(client, values()).unwrap_err(),
        page_query(client, values()).unwrap_err(),
    ] {
        let RunError::PlanLaunchKey { instance, source } = &error else {
            panic!("{error}");
        };
        assert_eq!(instance, "client");
        assert_eq!(source, &LaunchValueError::InvalidKey { key: "Net".into() });
        assert_eq!(error.to_string(), format!("instance 'client': {source}"));
    }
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
    let (missing, _) = missing_references(client, &Published::new(), &Session::new());
    assert_eq!(
        missing,
        [
            reference("server", "net.one"),
            reference("relay", "net.one"),
            reference("server", "net.two")
        ]
    );

    let published = Published::from([("server".into(), texts(&[("net.one", "1")]))]);
    let (missing, values) = missing_references(client, &published, &Session::new());
    assert_eq!(missing, [reference("relay", "net.one"), reference("server", "net.two")]);
    assert_eq!((values["net.a"].as_str(), values["net.b"].as_str()), ("1", "/1"));
}

#[test]
fn a_session_value_is_missing_only_while_there_is_none() {
    let plan = plan(&[
        "name = 'server'\nrole = 'server'\nlaunch = { 'net.ws.origins' = '{session:web.origin}' }",
        "name = 'browser'\ntarget = 'web'",
    ]);
    let server = &plan.instances()[0];
    let (missing, _) = missing_references(server, &Published::new(), &Session::new());
    let origin = LaunchReference {
        source: ReferenceSource::Session,
        key: "web.origin".into(),
    };
    assert_eq!(missing, [origin]);

    let session = page_session("http://127.0.0.1:41233".into());
    let (missing, values) = missing_references(server, &Published::new(), &session);
    assert!(missing.is_empty());
    assert_eq!(values["net.ws.origins"], "http://127.0.0.1:41233");
}

#[test]
fn each_role_of_a_plan_is_built_once_for_each_target() {
    let plan = plan(&[
        "name = 'client'\ncount = 2",
        "name = 'browser'\ntarget = 'web'\ncount = 2",
        "name = 'server'\nrole = 'server'",
        "name = 'spectator'",
    ]);
    let mut built = Vec::new();
    let launches = build_roles(&plan, |role, target| {
        built.push((role, target));
        Ok(PathBuf::from(match (role, target) {
            (RuntimeRole::Client, InstanceTarget::Native) => "player",
            (RuntimeRole::Client, InstanceTarget::Web) => "bundle",
            (RuntimeRole::Server, _) => "server",
        }))
    })
    .unwrap();
    assert_eq!(
        built,
        [
            (RuntimeRole::Client, InstanceTarget::Native),
            (RuntimeRole::Client, InstanceTarget::Web),
            (RuntimeRole::Server, InstanceTarget::Native),
        ]
    );
    let products: Vec<(&str, &str)> = launches
        .iter()
        .map(|launch| (launch.instance.name(), launch.product.to_str().unwrap()))
        .collect();
    assert_eq!(
        products,
        [
            ("client-1", "player"),
            ("client-2", "player"),
            ("browser-1", "bundle"),
            ("browser-2", "bundle"),
            ("server", "server"),
            ("spectator", "player"),
        ]
    );
}

#[test]
fn a_plan_that_cannot_run_is_refused_in_the_same_words_without_one_of_its_games() {
    let unknown = CompanionPlan::resolve(&versus(&["name = 'client'"]), "duel", "client");
    assert_eq!(
        unknown.err().unwrap().to_string(),
        "the project has no plan 'duel'; its plans are: versus"
    );
    let session = "name = 'client'\nlaunch = { 'game.token' = '{session:token}' }";
    let world = "name = 'client'\nworld = 'assets/a.acacia'\nlaunch = { 'world.startup' = 'assets/a.acacia' }";
    let essential = "name = 'client'\ntarget = 'web'\nessential = true";
    for client in [session, world, essential] {
        let instances = ["name = 'server'\nrole = 'server'", client];
        let refused = resolved(&instances).unwrap_err().to_string();
        for replaced in ["server", "client"] {
            assert_eq!(companions(&instances, replaced).err().unwrap().to_string(), refused);
        }
    }
}

#[test]
fn an_unknown_instance_is_refused_with_the_instances_of_its_plan() {
    let error = companions(
        &["name = 'server'\nrole = 'server'", "name = 'client'\ncount = 2"],
        "client",
    )
    .err()
    .unwrap();
    assert_eq!(
        error.to_string(),
        "plan 'versus' has no instance 'client'; its instances are: server, client-1, client-2"
    );
}

#[test]
fn an_instance_on_the_web_cannot_be_replaced() {
    let error = companions(&["name = 'client'", "name = 'browser'\ntarget = 'web'"], "browser")
        .err()
        .unwrap();
    assert_eq!(
        error.to_string(),
        "instance 'browser' runs on the web, and only a native instance can be replaced; replace another instance, \
         or set its target to 'native'"
    );
}

#[test]
fn an_instance_that_another_one_refers_to_cannot_be_replaced() {
    let instances = [
        "name = 'server'\nrole = 'server'",
        "name = 'relay'\nlaunch = { 'game.id' = '{server:game.id}' }",
        "name = 'client'\nlaunch = { 'net.connect' = '{relay:net.bound.quic}' }",
    ];
    for (replaced, instance, key) in [("server", "relay", "game.id"), ("relay", "client", "net.bound.quic")] {
        assert_eq!(
            companions(&instances, replaced).err().unwrap().to_string(),
            format!(
                "instance '{instance}' refers to '{{{replaced}:{key}}}', and what replaces '{replaced}' publishes \
                 nothing; replace another instance, or remove the reference"
            )
        );
    }
    assert_eq!(companions(&instances, "client").unwrap().replaced().name(), "client");
}

#[test]
fn plans_that_share_their_products_build_each_role_once_and_never_for_the_replaced_instance_alone() {
    let duel = ["name = 'server'\nrole = 'server'", "name = 'client'"];
    let crowd = ["name = 'server'\nrole = 'server'", "name = 'client'", "name = 'bot'"];
    let project = tempfile::tempdir().unwrap();
    let mut builds = builds(project.path());
    let mut built = Vec::new();
    for (instances, expected) in [
        (&duel[..], &[RuntimeRole::Server][..]),
        (&duel, &[RuntimeRole::Server]),
        (&crowd, &[RuntimeRole::Server, RuntimeRole::Client]),
    ] {
        companions(instances, "client")
            .unwrap()
            .launch(&mut builds, |_, role, _, _| {
                built.push(role);
                Ok(PathBuf::from("game"))
            })
            .unwrap();
        assert_eq!(built, expected);
    }
}

#[test]
fn a_build_that_fails_leaves_no_product_behind() {
    let plan = companions(&["name = 'server'\nrole = 'server'", "name = 'client'"], "client").unwrap();
    let project = tempfile::tempdir().unwrap();
    let mut builds = builds(project.path());
    for _ in 0..2 {
        let failed = plan.launch(&mut builds, |_, _, _, _| Err(RunError::Interrupted));
        assert!(matches!(failed, Err(RunError::Interrupted)));
    }
    plan.launch(&mut builds, |_, _, _, _| Ok("game".into())).unwrap();
}

#[test]
fn each_run_bundles_its_games_into_a_folder_of_its_own_from_the_same_source() {
    let project = tempfile::tempdir().unwrap();
    let plan = companions(
        &[
            "name = 'server'\nrole = 'server'",
            "name = 'browser'\ntarget = 'web'",
            "name = 'bot'",
            "name = 'client'",
        ],
        "client",
    )
    .unwrap();
    let runs: [Vec<_>; 2] = std::array::from_fn(|_| {
        let mut requests = Vec::new();
        plan.launch(&mut builds(project.path()), |source, role, runs_on, bundle_dir| {
            let GameSource {
                project_dir,
                profile,
                target,
                overrides,
            } = source;
            assert_eq!(
                (project_dir.as_path(), *profile, *target, overrides),
                (
                    project.path(),
                    BuildProfile::Dev,
                    TargetPlatform::detect_host(),
                    &EnvOverrides::default()
                )
            );
            requests.push((role, runs_on, bundle_dir.to_owned()));
            Ok(bundle_dir.join("game"))
        })
        .unwrap();
        requests
    });
    let games: Vec<_> = runs[0].iter().map(|(role, runs_on, _)| (*role, *runs_on)).collect();
    assert_eq!(
        games,
        [
            (RuntimeRole::Server, InstanceTarget::Native),
            (RuntimeRole::Client, InstanceTarget::Web),
            (RuntimeRole::Client, InstanceTarget::Native),
        ]
    );
    let host = TargetPlatform::detect_host().package_token();
    let folders = runs.each_ref().map(|requests| {
        let folder = requests[0].2.parent().unwrap().to_owned();
        let bundles: Vec<_> = requests
            .iter()
            .map(|(_, _, bundle_dir)| bundle_dir.strip_prefix(&folder).unwrap().to_str().unwrap().to_owned())
            .collect();
        assert_eq!(
            bundles,
            [format!("server-{host}"), "client-web".into(), format!("client-{host}")]
        );
        folder
    });
    assert_ne!(folders[0], folders[1]);
    for folder in folders {
        assert_eq!(folder.parent().unwrap(), project.path().join("builds/runs"));
    }
}

#[test]
fn a_role_the_plan_does_not_use_is_not_built_and_a_failed_build_ends_the_run() {
    let plan = plan(&["name = 'server'\nrole = 'server'", "name = 'client'"]);
    let mut built = Vec::new();
    let error = build_roles(&plan, |role, target| {
        built.push((role, target));
        Err(RunError::Interrupted)
    })
    .err()
    .unwrap();
    assert!(matches!(error, RunError::Interrupted), "{error}");
    assert_eq!(built, [(RuntimeRole::Server, InstanceTarget::Native)]);
}
