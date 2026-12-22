//! `acacia mcp` on one project, whatever is open there: an agent's call goes
//! where the same `acacia run` goes.

use super::{
    any_route::{Fixture, LAUNCHER, PROJECT, SESSION, WINDOW},
    routing::recording_sessions,
    *,
};
use crate::mcp::support::{McpProcess, StdioClient, call, tool_outcome};
use acacia_editor_protocol::routes::api;

/// An agent on the project of `fixture`.
async fn agent(fixture: &Fixture) -> StdioClient {
    let mut server = McpProcess::command();
    server
        .arg("--project")
        .arg(fixture.project())
        .env("ACACIA_HOME", fixture.home());
    let child = server.spawn().unwrap();
    StdioClient::over(McpProcess { child }).await
}

/// The names of every route the agent can call.
async fn listed(agent: &mut StdioClient) -> Vec<String> {
    let page = tool_outcome(agent, "list", json!({"limit":500})).await.unwrap();
    assert_eq!(page["nextOffset"], Value::Null, "{page}");
    let tools = page["tools"].as_array().unwrap();
    tools
        .iter()
        .map(|tool| tool["name"].as_str().unwrap().to_owned())
        .collect()
}

async fn refused(agent: &mut StdioClient, run: Value, names: &[&str]) {
    let refusal = tool_outcome(agent, "run", run).await.unwrap_err();
    assert!(names.iter().all(|name| refusal.contains(name)), "{refusal}");
}

#[tokio::test]
async fn one_server_uses_the_headless_editor_while_it_is_open() {
    let fixture = Fixture::new();
    let project = fixture.project();
    let mut agent = agent(&fixture).await;
    let project_run = json!({"operation":PROJECT});

    assert!(call(&mut agent, LAUNCHER, json!({})).await.unwrap().is_array());
    assert_eq!(recording_sessions(&project), 0);
    let here = call(&mut agent, PROJECT, json!({})).await.unwrap();
    assert!(!here.is_null());
    assert_eq!(recording_sessions(&project), 1);
    for operation in [SESSION, WINDOW] {
        let names = [operation, api::LAUNCHER_EDITOR_START];
        refused(&mut agent, json!({"operation":operation}), &names).await;
    }
    let without = listed(&mut agent).await;
    assert!(
        [LAUNCHER, PROJECT]
            .iter()
            .all(|name| without.iter().any(|listed| listed == name))
    );
    assert!(!without.iter().any(|listed| listed == SESSION));

    let editor = fixture.start_editor();
    let session = open_editor(&project).unwrap()["endpoint"]["session"].take();
    let job = tool_outcome(&mut agent, "run", project_run.clone()).await.unwrap();
    let id = job["jobId"].as_str().unwrap();
    assert!(id.starts_with(session.as_str().unwrap()), "{id} is not of {session}");
    assert_eq!(call(&mut agent, PROJECT, json!({})).await.unwrap(), here);
    assert!(call(&mut agent, SESSION, json!({})).await.unwrap()["nodes"].is_array());
    let window = call(&mut agent, WINDOW, json!({})).await.unwrap_err();
    assert!(window.contains("a headless editor does not serve"), "{window}");
    assert!(call(&mut agent, LAUNCHER, json!({})).await.unwrap().is_array());
    assert!(listed(&mut agent).await.iter().any(|listed| listed == SESSION));
    assert_eq!(
        recording_sessions(&project),
        2,
        "one of the server and one of the editor"
    );

    editor.close();
    let job = tool_outcome(&mut agent, "run", project_run).await.unwrap();
    let id = job["jobId"].as_str().unwrap();
    assert!(!id.starts_with(session.as_str().unwrap()), "{id} is of {session}");
    assert_eq!(call(&mut agent, PROJECT, json!({})).await.unwrap(), here);
    assert_eq!(recording_sessions(&project), 2);
    refused(&mut agent, json!({"operation":SESSION}), &[api::LAUNCHER_EDITOR_START]).await;
    agent.shutdown().await;
}

#[tokio::test]
async fn a_windowed_editor_gets_all_calls_but_those_of_the_launcher() {
    let fixture = Fixture::new();
    let project = fixture.project();
    let window = Window::open(&project, |run| run["operation"].clone());
    let mut agent = agent(&fixture).await;
    for operation in [PROJECT, SESSION, WINDOW] {
        assert_eq!(call(&mut agent, operation, json!({})).await.unwrap(), operation);
        let received = window.received().pop().unwrap();
        assert_eq!(received, json!({"operation":operation,"args":{},"caller":"agent"}));
    }
    let asked = window.received().len();
    assert!(call(&mut agent, LAUNCHER, json!({})).await.unwrap().is_array());
    assert_eq!(window.received().len(), asked);
    assert_eq!(recording_sessions(&project), 0);
    agent.shutdown().await;
}

#[tokio::test]
async fn a_call_that_no_one_place_can_do_starts_nowhere() {
    let fixture = Fixture::new();
    let project = fixture.project();
    let mut agent = agent(&fixture).await;
    let launcher_and = |operation| json!({"batch":[{"operation":LAUNCHER},{"operation":operation}]});
    let refused_anywhere = async |agent: &mut StdioClient| {
        let names = [LAUNCHER, SESSION, "send them apart"];
        refused(agent, launcher_and(SESSION), &names).await;
        for operation in [PROJECT, LAUNCHER] {
            refused(
                agent,
                json!({"operation":operation,"atomic":true}),
                &[operation, "atomic"],
            )
            .await;
            let guarded = json!({"operation":operation,"expectRevision":1});
            refused(agent, guarded, &[operation, "expectRevision"]).await;
        }
        let focus = json!({"operation":api::LAUNCHER_FOCUS});
        refused(agent, focus, &[api::LAUNCHER_FOCUS, "not_for_agents"]).await;
    };

    refused_anywhere(&mut agent).await;
    assert_eq!(recording_sessions(&project), 0);
    let job = tool_outcome(&mut agent, "run", launcher_and(PROJECT)).await.unwrap();
    let job = crate::mcp::support::ended(&mut agent, &job["jobId"]).await;
    assert_eq!(job["result"]["results"].as_array().unwrap().len(), 2, "{job}");
    assert_eq!(recording_sessions(&project), 1);

    let window = Window::open(&project, |_| Value::Null);
    refused_anywhere(&mut agent).await;
    let names = [LAUNCHER, PROJECT, "send them apart"];
    refused(&mut agent, launcher_and(PROJECT), &names).await;
    assert_eq!(window.received(), [] as [Value; 0]);
    agent.shutdown().await;
}
