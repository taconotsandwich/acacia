use acacia_editor_rs::{
    agentic::{agentic_tool, AgenticError, AgenticSchema},
    EditorContext, EditorPluginSession,
};
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Deserialize, Serialize, AgenticSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Item {
    display_name: String,
    count: u32,
}

#[agentic_tool("fixture.echo", description = "Return a typed item", kind = "query")]
fn echo(item: Item) -> Item {
    item
}

#[agentic_tool("fixture.fail")]
fn fail() -> Result<(), AgenticError> {
    Err(AgenticError::new("fixture_failure", "Expected failure"))
}

#[agentic_tool("fixture.host", kind = "query")]
fn host(name: String) -> Result<serde_json::Value, AgenticError> {
    EditorContext::current()
        .map_err(|e| AgenticError::new("context", e))?
        .invoke("fixture.read", json!({"name": name}))
        .map_err(|e| AgenticError::new("host", e))
}

#[test]
fn generated_tools_describe_decode_invoke_and_retire() {
    let session = EditorPluginSession::new(|api, args| {
        assert_eq!(api, "fixture.read");
        Ok(args)
    });
    let tools = session.call("agenticList", &json!({})).unwrap();
    let echo = tools
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "fixture.echo")
        .unwrap();
    assert_eq!(echo["kind"], "query");
    assert_eq!(echo["inputSchema"]["additionalProperties"], false);
    assert!(echo["inputSchema"]["$defs"]["Item"]["properties"]
        .get("displayName")
        .is_some());
    let args = json!({"operation":"fixture.echo","args":{"item":{"displayName":"x","count":3}}});
    assert_eq!(
        session.call("agenticRun", &args).unwrap()["value"],
        args["args"]["item"]
    );
    let invalid =
        json!({"operation":"fixture.echo","args":{"item":{"displayName":"x","count":-1}}});
    assert_eq!(
        session.call("agenticRun", &invalid).unwrap()["error"]["code"],
        "invalid_arguments"
    );
    assert_eq!(
        session
            .call("agenticRun", &json!({"operation":"fixture.fail"}))
            .unwrap()["error"]["code"],
        "fixture_failure"
    );
    assert_eq!(
        session
            .call(
                "agenticRun",
                &json!({"operation":"fixture.host","args":{"name":"held"}})
            )
            .unwrap()["value"],
        json!({"name":"held"})
    );
    session.shutdown();
    assert!(session.call("agenticList", &json!({})).is_err());
    assert!(session.call("agenticRun", &args).is_err());
}
