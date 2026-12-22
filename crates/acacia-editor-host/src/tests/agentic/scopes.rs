//! Which routes a headed and a headless editor list, run and refuse, by the
//! scope each route declares.

use super::*;
use crate::launcher::tests::launcher_in;
use crate::managed_editor::fixture::{MANAGED_TEST_LOCK, managed_editor_dir};
use crate::managed_editor::{
    CoreClrDeclarationProducer, DeclarationProducer, LoadedEditorDeclarations, shutdown_startup_session,
};
use crate::route_samples::request_for;
use crate::test_support::managed_editor::build_fixture_assembly;
use acacia_scripting_tools::RouteScope;
use routes::{RouteSpec, api};
use std::collections::BTreeSet;

const EDITOR_SOURCE: &str = r#"
using Acacia.Editor;
using Acacia.Editor.Routes;
using Acacia.Editor.Windows;

[EditorWindow("scope-fixture")]
public sealed class ScopeFixture : EditorWindow { }

public static class ScopeRoutes
{
    [Route("Studio.Editor.Session.Levels.Next", Scope = RouteScope.Session, Kind = RouteKind.Query)]
    public static int Next(int level) => level + 1;

    [Route("Studio.Editor.Session.Levels.Reset", Scope = RouteScope.Session, Agent = false)]
    public static string Reset() => "reset";

    [Route("Studio.Editor.Window.Repaint", Scope = RouteScope.Window)]
    public static string Repaint() => "repainted";
}
"#;

const NEXT: &str = "Studio.Editor.Session.Levels.Next";
const RESET: &str = "Studio.Editor.Session.Levels.Reset";
const REPAINT: &str = "Studio.Editor.Window.Repaint";

/// An editor with a project and C# editor code open.
struct Editor {
    services: Rc<EditorServices>,
    directory: tempfile::TempDir,
}

impl Editor {
    fn open(headless: bool) -> Self {
        crate::initialize_editor_registry();
        let directory = tempfile::tempdir().unwrap();
        let (session, _) = EditorSession::create_project(directory.path().join("project"), None).unwrap();
        let session = session.with_launcher(launcher_in(&directory.path().join("user")));
        let services = if headless {
            Rc::new(EditorServices::headless(session).unwrap())
        } else {
            crate::editor_services::fixture::services_for_session(session)
        };
        Self { services, directory }
    }

    fn load_managed_code(&self) {
        let assembly = build_fixture_assembly(&managed_editor_dir(), self.directory.path(), EDITOR_SOURCE);
        let document = CoreClrDeclarationProducer
            .startup_declarations(Some(&assembly), None, &[], &|_| Ok(()))
            .unwrap();
        self.services
            .install_extensions(LoadedEditorDeclarations::from_provider(
                document,
                ExtensionProvider::CoreClr,
            ))
            .unwrap();
    }

    /// The registry routes `list` names, across all of its pages.
    fn listed(&self) -> BTreeSet<String> {
        let mut listed = BTreeSet::new();
        let mut offset = Some(0);
        while let Some(start) = offset {
            let page = invoke(&self.services, "list", json!({"offset":start,"limit":MAX_LIST_LIMIT}));
            assert!(page.is_success(), "{page:?}");
            let page = serde_json::to_value(page.value).unwrap();
            listed.extend(
                page["tools"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|tool| tool["name"].as_str().unwrap().to_owned())
                    .filter(|name| routes::route_spec(name).is_some()),
            );
            offset = page["nextOffset"].as_u64();
        }
        listed
    }

    /// The fixture's own routes `list` names, for a call with `arguments`.
    fn listed_script_routes(&self, mut arguments: Value) -> Vec<String> {
        arguments["query"] = json!("Studio.");
        let page = invoke(&self.services, "list", arguments);
        assert!(page.is_success(), "{page:?}");
        serde_json::to_value(page.value).unwrap()["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|tool| tool["name"].as_str().unwrap().to_owned())
            .collect()
    }

    /// Runs one route to its end, or gives the code it is refused with.
    fn run(&self, api: &str, arguments: Value) -> Result<Value, Value> {
        let submitted = invoke(&self.services, "run", json!({"operation":api,"args":arguments}));
        let accepted = submitted.is_success();
        let value = serde_json::to_value(submitted.value).unwrap();
        if !accepted {
            return Err(value["error"]["code"].clone());
        }
        let job = finish(&self.services, value);
        assert_eq!(job["status"], "succeeded", "{api}: {job}");
        Ok(job["result"].clone())
    }

    /// The error a request answers when it reaches the editor without `run`.
    fn dispatch_error(&self, spec: &RouteSpec) -> acacia_editor_protocol::EditorHostError {
        let metrics = EditorSurfaceMetrics {
            world: None,
            asset_preview: None,
            game_view: None,
        };
        let request = request_for(spec);
        self.services
            .dispatch(&acacia_editor::host::EditorHost, metrics, &request)
            .error
            .unwrap_or_else(|| panic!("{} was served", spec.api))
    }
}

/// The routes only the `acacia` command line serves.
const COMMAND_LINE_ROUTES: [&str; 13] = [
    api::PROJECT_CHECK,
    api::PROJECT_DOCTOR,
    api::PROJECT_RUN,
    api::PROJECT_TEST_LIST,
    api::PROJECT_TEST_RUN,
    api::PROJECT_PACKAGES_INSTALL,
    api::PROJECT_PACKAGES_ADD,
    api::PROJECT_PACKAGES_REMOVE,
    api::PROJECT_PACKAGES_UPDATE,
    api::PROJECT_PACKAGES_LIST,
    api::PROJECT_PACKAGES_OVERRIDE_PATH,
    api::PROJECT_PACKAGES_NEW,
    api::PROJECT_PACKAGES_PUBLISH,
];

/// The route only the open launcher app serves.
const LAUNCHER_APP_ROUTES: [&str; 1] = [api::LAUNCHER_FOCUS];

fn specs_in(scopes: &[RouteScope]) -> BTreeSet<String> {
    routes::route_specs()
        .filter(|spec| {
            scopes.contains(&spec.scope)
                && !COMMAND_LINE_ROUTES.contains(&spec.api)
                && !LAUNCHER_APP_ROUTES.contains(&spec.api)
        })
        .map(|spec| spec.api.to_owned())
        .collect()
}

#[test]
fn each_editor_serves_the_routes_of_its_scopes_and_refuses_the_others() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    use RouteScope::{Launcher, Project, Session, Window};
    let samples = [
        (Project, api::PROJECT_ENGINE_PACKAGES_LIST, json!({})),
        (Launcher, api::LAUNCHER_PROJECTS_LIST, json!({})),
        (Session, api::EDITOR_SESSION_SNAPSHOT, json!({})),
        (
            Window,
            api::EDITOR_WINDOW_DOCK_SELECT_PANEL,
            json!({"panel":"inspector"}),
        ),
        (
            Window,
            api::EDITOR_WINDOW_WINDOWS_OPEN,
            json!({"windowType":"ScopeFixture"}),
        ),
    ];
    for (headless, served) in [
        (false, &[Project, Launcher, Session, Window][..]),
        (true, &[Project, Launcher, Session][..]),
    ] {
        let editor = Editor::open(headless);
        editor.load_managed_code();
        assert_eq!(editor.listed(), specs_in(served), "headless {headless}");
        for (scope, api, arguments) in &samples {
            assert_eq!(routes::route_spec(api).unwrap().scope, *scope, "{api}");
            let outcome = editor.run(api, arguments.clone());
            if served.contains(scope) {
                assert!(outcome.is_ok(), "headless {headless}, {api}: {outcome:?}");
            } else {
                assert_eq!(outcome, Err(json!("wrong_scope")), "headless {headless}, {api}");
            }
        }
        assert_eq!(
            editor.services.dock().borrow().is_panel_mounted("scope-fixture"),
            !headless,
            "the C# window shows only where Windows.Open ran"
        );
        for api in COMMAND_LINE_ROUTES {
            assert_eq!(editor.run(api, json!({})), Err(json!("missing_tool")), "{api}");
        }
        editor.services.shutdown_with_host();
        shutdown_startup_session().unwrap();
    }
}

#[test]
fn a_script_route_is_listed_and_runs_where_its_scope_is_served() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    for headless in [false, true] {
        let editor = Editor::open(headless);
        editor.load_managed_code();
        assert_eq!(editor.run(NEXT, json!({"level":1})), Ok(json!({"value":2})));
        let describe_window = invoke(&editor.services, "list", json!({"operation":REPAINT}));
        if headless {
            assert_eq!(editor.listed_script_routes(json!({})), [NEXT, RESET]);
            assert_eq!(editor.run(REPAINT, json!({})), Err(json!("wrong_scope")));
            let refused = serde_json::to_value(describe_window.value).unwrap();
            assert_eq!(refused["error"]["code"], "wrong_scope", "{refused}");
        } else {
            assert_eq!(editor.listed_script_routes(json!({})), [NEXT, RESET, REPAINT]);
            assert_eq!(editor.run(REPAINT, json!({})), Ok(json!({"value":"repainted"})));
            assert!(describe_window.is_success(), "{describe_window:?}");
        }
        editor.services.shutdown_with_host();
        shutdown_startup_session().unwrap();
    }
}

#[cfg(feature = "acacia-agent")]
#[test]
fn an_agent_neither_lists_nor_runs_a_script_route_marked_against_it() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let editor = Editor::open(true);
    editor.load_managed_code();
    assert_eq!(editor.listed_script_routes(json!({"caller":"client"})), [NEXT, RESET]);
    assert_eq!(editor.listed_script_routes(json!({"caller":"agent"})), [NEXT]);
    let refused = invoke(
        &editor.services,
        "run",
        json!({"operation":RESET,"args":{},"caller":"agent"}),
    );
    assert!(!refused.is_success(), "{refused:?}");
    let refused = serde_json::to_value(refused.value).unwrap();
    assert_eq!(refused["error"]["code"], "not_for_agents", "{refused}");
    assert_eq!(editor.run(RESET, json!({})), Ok(json!({"value":"reset"})));
    editor.services.shutdown_with_host();
    shutdown_startup_session().unwrap();
}

#[test]
fn a_headless_editor_names_the_scope_of_every_window_route_it_refuses() {
    let editor = Editor::open(true);
    for spec in routes::route_specs().filter(|spec| spec.scope == RouteScope::Window) {
        let error = editor.dispatch_error(spec);
        assert_eq!(error.kind, EditorHostErrorKind::State, "{}: {error:?}", spec.api);
        assert!(
            error.message.contains(spec.api) && error.message.contains("window scope"),
            "{}: {error:?}",
            spec.api
        );
    }
    editor.services.shutdown_with_host();
}

#[test]
fn an_editor_without_csharp_code_neither_lists_nor_runs_the_routes_it_serves() {
    let editor = Editor::open(false);
    let open = routes::route_spec(api::EDITOR_WINDOW_WINDOWS_OPEN).unwrap();
    let listed = editor.listed();
    assert!(!listed.contains(open.api));
    assert!(listed.contains(api::EDITOR_WINDOW_DOCK_SELECT_PANEL));
    assert_eq!(
        editor.run(open.api, json!({"windowType":"ScopeFixture"})),
        Err(json!("missing_tool"))
    );
    let error = editor.dispatch_error(open);
    assert_eq!(error.kind, EditorHostErrorKind::State, "{error:?}");
    assert!(error.message.contains("none is loaded"), "{error:?}");
    editor.services.shutdown_with_host();
}

#[test]
fn a_headless_editor_refuses_to_bake_reflections_it_draws_no_frames_for() {
    let editor = Editor::open(true);
    let error = editor.dispatch_error(routes::route_spec(api::EDITOR_SESSION_LIGHTING_BAKE_REFLECTIONS).unwrap());
    assert_eq!(error.kind, EditorHostErrorKind::State, "{error:?}");
    assert!(error.message.contains("a headless editor draws none"), "{error:?}");
    editor.services.shutdown_with_host();
}
