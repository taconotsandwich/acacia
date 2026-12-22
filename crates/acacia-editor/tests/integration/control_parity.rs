use std::{collections::BTreeMap, path::Path};

use acacia_editor::{host::EditorHost, protocol::dispatch_session_line, session::EditorSession};
use acacia_editor_protocol::{EditorHostRequest, EditorHostResponse, EditorHostValue};
use acacia_editor_test_support::{ObservedNode, WorldAuthoringDriver, WorldAuthoringObservation, run_world_authoring};

trait RequestDispatcher {
    fn session(&mut self) -> &mut EditorSession;

    fn dispatch(&mut self, request: EditorHostRequest) -> Result<Option<EditorHostValue>, String>;
}

struct DirectHostDriver {
    host: EditorHost,
    session: EditorSession,
}

impl DirectHostDriver {
    fn new() -> Self {
        crate::initialize_editor_registry();
        Self {
            host: EditorHost::new(),
            session: EditorSession::new(),
        }
    }
}

impl RequestDispatcher for DirectHostDriver {
    fn session(&mut self) -> &mut EditorSession {
        &mut self.session
    }

    fn dispatch(&mut self, request: EditorHostRequest) -> Result<Option<EditorHostValue>, String> {
        response_value(self.host.dispatch(&mut self.session, request))
    }
}

struct NdjsonDriver {
    host: EditorHost,
    session: EditorSession,
}

impl NdjsonDriver {
    fn new() -> Self {
        crate::initialize_editor_registry();
        Self {
            host: EditorHost::new(),
            session: EditorSession::new(),
        }
    }
}

impl RequestDispatcher for NdjsonDriver {
    fn session(&mut self) -> &mut EditorSession {
        &mut self.session
    }

    fn dispatch(&mut self, request: EditorHostRequest) -> Result<Option<EditorHostValue>, String> {
        let line = acacia_editor_protocol::encode_request(&request).map_err(|err| err.to_string())?;
        let reply = dispatch_session_line(&self.host, &mut self.session, &line).json;
        let reply = acacia_editor_protocol::decode_response(&reply).map_err(|err| err.to_string())?;
        response_value(reply)
    }
}

struct WorldDriver<D>(D);

impl<D: RequestDispatcher> WorldAuthoringDriver for WorldDriver<D> {
    type Error = String;

    fn create_project(&mut self, path: &Path) -> Result<(), Self::Error> {
        EditorSession::create_project(path, None).map_err(|error| error.to_string())?;
        let opened = self.0.session().replace_project(path);
        opened.map(drop).map_err(|error| error.to_string())
    }

    fn create_top_level_general_node(&mut self, name: &str) -> Result<String, Self::Error> {
        let options = object([("name", name.into()), ("dimension", "general".into())]);
        self.value("Acacia.Editor.Session.WorldNodes.CreateNode", [("options", options)])?
            .and_then(|value| value.as_str().map(str::to_string))
            .ok_or_else(|| "CreateNode did not return a node id".to_string())
    }

    fn select_node(&mut self, node_id: &str) -> Result<(), Self::Error> {
        self.command("Acacia.Editor.Session.Selection.Set", [("node", node_id.into())])
    }

    fn rename_node(&mut self, node_id: &str, name: &str) -> Result<(), Self::Error> {
        self.command(
            "Acacia.Editor.Session.WorldNodes.Rename",
            [("node", node_id.into()), ("name", name.into())],
        )
    }

    fn set_node_enabled(&mut self, node_id: &str, enabled: bool) -> Result<(), Self::Error> {
        self.command(
            "Acacia.Editor.Session.WorldNodes.SetEnabled",
            [("node", node_id.into()), ("enabled", enabled.into())],
        )
    }

    fn node(&mut self, node_id: &str) -> Result<ObservedNode, Self::Error> {
        let value = self
            .value("Acacia.Editor.Session.WorldNodes.GetNode", [("node", node_id.into())])?
            .ok_or_else(|| "GetNode returned no value".to_string())?;
        observed_node(value)
    }

    fn active_node(&mut self) -> Result<Option<String>, Self::Error> {
        match self.value("Acacia.Editor.Session.Selection.Active", [])? {
            Some(EditorHostValue::Null) | None => Ok(None),
            Some(EditorHostValue::String(node)) => Ok(Some(node)),
            Some(other) => Err(format!("Selection.Active returned {other:?}")),
        }
    }

    fn selected_nodes(&mut self) -> Result<Vec<String>, Self::Error> {
        let Some(EditorHostValue::List(nodes)) = self.value("Acacia.Editor.Session.Selection.Nodes", [])? else {
            return Err("Selection.Nodes did not return a list".to_string());
        };
        nodes
            .into_iter()
            .map(|node| match node {
                EditorHostValue::String(node) => Ok(node),
                other => Err(format!("Selection.Nodes contained {other:?}")),
            })
            .collect()
    }
}

impl<D: RequestDispatcher> WorldDriver<D> {
    fn command<const N: usize>(&mut self, api: &str, arguments: [(&str, EditorHostValue); N]) -> Result<(), String> {
        let mut request = EditorHostRequest::new(api);
        request.arguments = arguments
            .into_iter()
            .map(|(name, value)| (name.to_string(), value))
            .collect();
        self.0.dispatch(request).map(|_| ())
    }

    fn value<const N: usize>(
        &mut self,
        api: &str,
        arguments: [(&str, EditorHostValue); N],
    ) -> Result<Option<EditorHostValue>, String> {
        let mut request = EditorHostRequest::new(api);
        request.arguments = arguments
            .into_iter()
            .map(|(name, value)| (name.to_string(), value))
            .collect();
        self.0.dispatch(request)
    }
}

fn response_value(response: EditorHostResponse) -> Result<Option<EditorHostValue>, String> {
    match response.error {
        Some(error) => Err(format!("{:?}: {}", error.kind, error.message)),
        None => Ok(response.value),
    }
}

fn object(entries: impl IntoIterator<Item = (&'static str, EditorHostValue)>) -> EditorHostValue {
    EditorHostValue::Object(
        entries
            .into_iter()
            .map(|(name, value)| (name.to_string(), value))
            .collect::<BTreeMap<_, _>>(),
    )
}

fn observed_node(value: EditorHostValue) -> Result<ObservedNode, String> {
    let EditorHostValue::Object(mut fields) = value else {
        return Err("GetNode did not return an object".to_string());
    };
    let id = take_string(&mut fields, "node")?;
    let name = take_string(&mut fields, "name")?;
    let enabled = match fields.remove("isActive") {
        Some(EditorHostValue::Bool(enabled)) => enabled,
        other => return Err(format!("GetNode isActive was {other:?}")),
    };
    let parent = match fields.remove("parent") {
        Some(EditorHostValue::Null) | None => None,
        Some(EditorHostValue::String(parent)) => Some(parent),
        other => return Err(format!("GetNode parent was {other:?}")),
    };
    Ok(ObservedNode {
        id,
        name,
        parent,
        enabled,
    })
}

fn take_string(fields: &mut BTreeMap<String, EditorHostValue>, name: &str) -> Result<String, String> {
    match fields.remove(name) {
        Some(EditorHostValue::String(value)) => Ok(value),
        other => Err(format!("GetNode {name} was {other:?}")),
    }
}

#[test]
fn direct_host_and_ndjson_session_have_world_authoring_parity() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let mut direct = WorldDriver(DirectHostDriver::new());
    let mut ndjson = WorldDriver(NdjsonDriver::new());

    let direct = run_world_authoring(&mut direct, &temp.path().join("direct")).unwrap();
    let ndjson = run_world_authoring(&mut ndjson, &temp.path().join("ndjson")).unwrap();

    assert_eq!(direct, WorldAuthoringObservation::expected());
    assert_eq!(ndjson, direct);
}
