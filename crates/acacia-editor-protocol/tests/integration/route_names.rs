//! Every route is named for its scope, then `<Service>.<Operation>` or the
//! operation alone, so an agent that reads a name knows what the route acts on
//! and can guess where its neighbours live.

use acacia_editor_protocol::routes::route_specs;
use acacia_scripting_tools::RouteScope;

/// Each scope with the prefix of its names and the segment that prefix ends in.
const SCOPES: [(RouteScope, &str, &str); 4] = [
    (RouteScope::Launcher, "Acacia.Launcher.", "Launcher"),
    (RouteScope::Project, "Acacia.Project.", "Project"),
    (RouteScope::Session, "Acacia.Editor.Session.", "Session"),
    (RouteScope::Window, "Acacia.Editor.Window.", "Window"),
];

#[test]
fn route_names_name_their_scope_a_service_and_an_operation() {
    crate::initialize_editor_registry();
    let violations = route_specs()
        .filter_map(|spec| naming_problem(spec.api, spec.scope).map(|problem| format!("{}: {problem}", spec.api)))
        .collect::<Vec<_>>();

    assert!(
        violations.is_empty(),
        "route names must be <scope>.<Service>.<Operation> or <scope>.<Operation>:\n{}",
        violations.join("\n")
    );
}

#[test]
fn a_name_that_breaks_a_rule_is_refused() {
    for (api, declared) in [
        ("Acacia.Project.Build", RouteScope::Session),
        ("Acacia.Editor.World.Selection", RouteScope::Session),
        ("Acacia.Editor.Session.Session.Status", RouteScope::Session),
        ("Acacia.Editor.Session.selection.Set", RouteScope::Session),
        ("Acacia.Editor.Session.World.Selection.Set", RouteScope::Session),
        ("Acacia.Editor.Session.", RouteScope::Session),
    ] {
        assert!(naming_problem(api, declared).is_some(), "{api} was accepted");
    }
    assert_eq!(
        naming_problem("Acacia.Editor.Window.Windows.Open", RouteScope::Window),
        None
    );
}

/// What is wrong with `api` as the name of a route that declares `declared`.
fn naming_problem(api: &str, declared: RouteScope) -> Option<String> {
    let Some((scope, prefix, segment)) = SCOPES.into_iter().find(|(_, prefix, _)| api.starts_with(prefix)) else {
        return Some("starts with no scope".to_string());
    };
    if declared != scope {
        return Some(format!(
            "is named for the {} scope but declares {}",
            scope.as_str(),
            declared.as_str()
        ));
    }
    let parts = api[prefix.len()..].split('.').collect::<Vec<_>>();
    if let Some(part) = parts.iter().find(|part| !is_pascal_case(part)) {
        return Some(format!("`{part}` is not a PascalCase identifier"));
    }
    if parts.len() > 2 {
        return Some(format!("has {} parts after {prefix}, not one or two", parts.len()));
    }
    (parts[0] == segment).then(|| format!("`{segment}` repeats its scope"))
}

fn is_pascal_case(part: &str) -> bool {
    let mut chars = part.chars();
    chars.next().is_some_and(|first| first.is_ascii_uppercase()) && chars.all(|rest| rest.is_ascii_alphanumeric())
}
