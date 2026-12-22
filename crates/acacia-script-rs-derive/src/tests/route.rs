use super::*;

fn refusal(attr: TokenStream, item: TokenStream) -> String {
    route(attr, item).expect_err("a refused route").to_string()
}

fn expansion(attr: TokenStream) -> String {
    route(
        attr,
        quote!(
            fn call() {}
        ),
    )
    .expect("an accepted route")
    .to_string()
}

#[test]
fn unsupported_signatures_have_explicit_diagnostics() {
    for (source, reason) in [
        (
            quote!(
                unsafe fn call() {}
            ),
            "Routes must be safe, non-generic Rust functions",
        ),
        (
            quote!(
                extern "C" fn call() {}
            ),
            "Routes must be safe, non-generic Rust functions",
        ),
        (
            quote!(
                fn call<T>(value: T) {}
            ),
            "Routes must be safe, non-generic Rust functions",
        ),
        (
            quote!(
                fn call(value: &str) {}
            ),
            "Route arguments must be owned JSON values",
        ),
        (
            quote!(
                fn call((a, b): (u32, u32)) {}
            ),
            "Route arguments need simple names",
        ),
        (
            quote!(
                fn call(&self) {}
            ),
            "Routes cannot take self",
        ),
        (
            quote!(
                fn call() -> Result {}
            ),
            "Use Result<T, RouteError>",
        ),
    ] {
        let shown = source.to_string();
        assert_eq!(
            refusal(quote!("Fixture.Project.Call", scope = "project"), source),
            reason,
            "{shown}"
        );
    }
    let refused = schema(quote!(
        struct Generic<T> {
            value: T,
        }
    ))
    .expect_err("a generic schema");
    assert_eq!(
        refused.to_string(),
        "RouteSchema supports non-generic structs and enums"
    );
}

#[test]
fn a_wrong_name_or_scope_is_refused() {
    for (attr, reason) in [
        (quote!(), "route requires a name"),
        (quote!(scope = "session"), "`route name` takes a non-empty string"),
        (quote!("Fixture.Project.Call"), "route requires `scope"),
        (
            quote!("Fixture.Project.Call", scope = "editor"),
            "scope must be launcher, project, session or window",
        ),
        (
            quote!("Fixture.Project.Call", scope = "Project"),
            "scope must be launcher, project, session or window",
        ),
        (
            quote!("Fixture.Project.Call", scope = "session"),
            "does not name the session scope",
        ),
        (
            quote!("Fixture.Editor.Window.Call", scope = "session"),
            "does not name the session scope",
        ),
        (
            quote!("fixture.call", scope = "session"),
            "does not name the session scope",
        ),
        (quote!("Acacia.Project.Call", scope = "project"), "the engine's owner"),
        (quote!("Fixture.Project.call", scope = "project"), "not PascalCase"),
    ] {
        let shown = attr.to_string();
        let refused = refusal(
            attr,
            quote!(
                fn call() {}
            ),
        );
        assert!(refused.contains(reason), "{shown}: {refused}");
    }
}

#[test]
fn a_wrong_kind_agent_or_argument_is_refused() {
    for (rest, reason) in [
        (quote!(kind = "unsafe"), "kind must be query or mutation"),
        (quote!(agent = "false"), "agent must be true or false"),
        (quote!(agent = 0), "agent must be true or false"),
        (quote!(description = 1), "`description` takes a non-empty string"),
        (quote!(title = "Call"), "Expected scope, kind, agent or description"),
        (
            quote!("Fixture.Project.Again"),
            "Expected scope, kind, agent or description",
        ),
        (quote!(scope = "project"), "each at most once"),
        (quote!(kind = "query", kind = "query"), "each at most once"),
        (quote!(agent = true, agent = true), "each at most once"),
        (quote!(description = "a", description = "b"), "each at most once"),
    ] {
        let shown = rest.to_string();
        let refused = refusal(
            quote!("Fixture.Project.Call", scope = "project", #rest),
            quote!(
                fn call() {}
            ),
        );
        assert!(refused.contains(reason), "{shown}: {refused}");
    }
}

/// The declaration document and the route's descriptor carry the same scope,
/// kind and agent mark.
#[test]
fn every_scope_kind_and_agent_mark_reaches_both_registrations() {
    for (scope, prefix, variant) in [
        ("launcher", "Launcher", "Launcher"),
        ("project", "Project", "Project"),
        ("session", "Editor.Session", "Session"),
        ("window", "Editor.Window", "Window"),
    ] {
        let name = format!("Fixture.{prefix}.Call");
        let tokens = expansion(quote!(#name, scope = #scope));
        assert!(tokens.contains(&format!("scope : \"{scope}\"")), "{tokens}");
        assert!(tokens.contains(&format!("RouteScope :: {variant}")), "{tokens}");
    }
    for (attr, kind, variant, agent) in [
        (quote!(), "mutation", "Mutation", true),
        (quote!(kind = "mutation", agent = true), "mutation", "Mutation", true),
        (quote!(kind = "query", agent = false), "query", "Query", false),
    ] {
        let tokens = expansion(quote!("Fixture.Project.Call", scope = "project", #attr));
        assert!(tokens.contains(&format!("kind : \"{kind}\"")), "{tokens}");
        assert!(tokens.contains(&format!("RouteKind :: {variant}")), "{tokens}");
        assert_eq!(tokens.matches(&format!("agent : {agent}")).count(), 2, "{tokens}");
    }
}
