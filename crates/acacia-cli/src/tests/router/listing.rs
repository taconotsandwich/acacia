use std::path::Path;

use acacia_editor_protocol::routes::route_specs;
use acacia_scripting_tools::RouteScope;
use serde_json::json;

use super::*;
use crate::tests::open_editor::{project, value, with_editor};

fn listed(project: Option<&Path>, args: &ListArguments) -> Result<Listing, CliError> {
    acacia_editor_client::block_on(list(Target::of(project), args)).unwrap()
}

fn names(listing: &Listing) -> Vec<String> {
    let tools = listing.page["tools"].as_array().unwrap();
    tools
        .iter()
        .map(|tool| tool["name"].as_str().unwrap().to_owned())
        .collect()
}

fn everything() -> ListArguments {
    ListArguments {
        limit: Some(MAX_LIST_LIMIT),
        ..Default::default()
    }
}

fn exactly(operation: &str) -> ListArguments {
    ListArguments {
        operation: Some(operation.into()),
        schema: true,
        ..Default::default()
    }
}

fn tool(name: &str) -> Value {
    json!({
        "name":name,"description":"Of the editor","scope":"session","kind":"query","agent":true,
        "inputSchema":{},"outputSchema":{},
    })
}

#[test]
fn without_an_editor_the_launcher_and_project_routes_are_listed_by_name() {
    let project = project();
    for project in [Some(project.path()), None] {
        let listing = listed(project, &everything()).unwrap();
        assert!(!listing.has_session);
        let names = names(&listing);
        assert!(names.is_sorted() && names.windows(2).all(|pair| pair[0] != pair[1]));
        for name in [
            api::PROJECT_CHECK,
            api::PROJECT_JOBS_READ_ARTIFACT,
            api::LAUNCHER_PROJECTS_LIST,
            api::LAUNCHER_FOCUS,
        ] {
            assert!(names.iter().any(|listed| listed == name), "{name}");
        }
        assert!(
            route_specs()
                .filter(|spec| matches!(spec.scope, RouteScope::Session | RouteScope::Window))
                .all(|spec| !names.iter().any(|listed| listed == spec.api))
        );
    }
}

#[test]
fn every_page_of_an_open_editor_is_listed_and_a_shared_route_once() {
    let project = project();
    let project = project.path();
    let mut pages = vec![
        value(json!({"tools":[tool("Game.Tools.Paint")],"nextOffset":null})),
        value(json!({"tools":[tool("Acacia.Editor.Session.Status"), tool(api::PROJECT_CHECK)],"nextOffset":2})),
    ];
    let args = ListArguments {
        schema: true,
        ..everything()
    };
    let (listing, requests) = with_editor(project, |_| pages.pop(), || listed(Some(project), &args).unwrap());
    assert!(listing.has_session);
    let names = names(&listing);
    assert!(names.is_sorted());
    for name in ["Game.Tools.Paint", api::EDITOR_SESSION_STATUS, api::PROJECT_CHECK] {
        assert_eq!(names.iter().filter(|listed| *listed == name).count(), 1, "{name}");
    }
    let check = names.iter().position(|name| name == api::PROJECT_CHECK).unwrap();
    assert_ne!(listing.page["tools"][check]["description"], "Of the editor");
    let offsets: Vec<_> = requests.iter().map(|request| &request["arguments"]["offset"]).collect();
    assert_eq!(offsets, [&Value::Null, &json!(2)]);
}

#[test]
fn one_route_is_described_by_who_serves_it() {
    let project = project();
    let project = project.path();
    let page = json!({"tools":[tool("Game.Tools.Paint")],"total":1,"nextOffset":null});
    let ((own, loaded), requests) = with_editor(
        project,
        |_| Some(value(page.clone())),
        || {
            (
                listed(Some(project), &exactly(api::PROJECT_CHECK)).unwrap(),
                listed(Some(project), &exactly("Game.Tools.Paint")).unwrap(),
            )
        },
    );
    assert_eq!(names(&own), [api::PROJECT_CHECK]);
    assert!(own.page["tools"][0]["inputSchema"]["properties"]["path"].is_object());
    assert_eq!(loaded.page, page);
    assert_eq!(requests.len(), 1, "{requests:?}");
    assert_eq!(requests[0]["arguments"]["operation"], "Game.Tools.Paint");

    let refused = |project| match listed(project, &exactly(api::EDITOR_SESSION_STATUS)) {
        Err(CliError::RouteRefused(refusal)) => refusal,
        _ => panic!("nobody serves it"),
    };
    for project in [Some(project), None] {
        let refusal = refused(project);
        assert_eq!(refusal.code, "wrong_scope");
        assert!(refusal.message.contains(api::LAUNCHER_EDITOR_START), "{refusal}");
    }
}

#[cfg(feature = "acacia-agent")]
#[test]
fn an_agent_is_told_which_routes_are_not_its_own() {
    let project = project();
    let agent = |args| ListArguments {
        caller: Caller::Agent,
        ..args
    };
    let names = names(&listed(Some(project.path()), &agent(everything())).unwrap());
    assert!(names.iter().any(|name| name == api::PROJECT_CHECK));
    for hidden in [api::LAUNCHER_FOCUS, api::PROJECT_PACKAGES_PUBLISH] {
        assert!(!names.iter().any(|name| name == hidden), "{hidden}");
        match listed(Some(project.path()), &agent(exactly(hidden))) {
            Err(CliError::RouteRefused(refusal)) => assert_eq!(refusal.code, "not_for_agents"),
            _ => panic!("{hidden} was described"),
        }
    }
}
