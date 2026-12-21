use super::*;
use crate::session_thread::SessionThread;
use serde_json::json;

#[test]
fn managed_graph_extensions_round_trip_through_coreclr_startup_host() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let dotnet = managed_editor_dir();
    let project = tempfile::tempdir().expect("create temporary project directory");
    let assembly = build_fixture_assembly(&dotnet, project.path(), FIXTURE_PLUGIN_SOURCE);

    write(
        &project.path().join("acacia.toml"),
        "[project]\nname = \"managed-graph-extensions\"\n[engine.packages]\nenabled = []\n",
    );
    let sources = project.path().join("assets/scripts/csharp");
    std::fs::create_dir_all(&sources).unwrap();
    write(&sources.join("fixture.csproj"), &fixture_project(&dotnet));
    let built = acacia_paths::editor_scripts_native_dir(project.path());
    std::fs::create_dir_all(&built).unwrap();
    let published = built.join(format!("{FIXTURE_ASSEMBLY}.dll"));
    std::fs::copy(&assembly, &published).unwrap();
    let assembly_list = acacia_paths::editor_script_metadata_assembly_list(project.path());
    std::fs::create_dir_all(assembly_list.parent().unwrap()).unwrap();
    write(&assembly_list, &format!("{}\n", published.display()));

    let project_path = project.path().to_path_buf();
    let thread = SessionThread::spawn_services(move || {
        let prepared = crate::startup::prepare_editor(&project_path, true, None, &|_| {})?;
        std::rc::Rc::try_unwrap(crate::editor_services::fixture::services_for_session(prepared.session))
            .map_err(|_| "unexpected fixture service owner".into())
    })
    .unwrap();
    let handle = thread.handle();
    handle
        .with_services(|services| services.initialize_extensions(true, &|_| {}))
        .unwrap()
        .unwrap();

    let domain = "acacia.editor_host_fixture.graph";
    let schemas = call_graph("graphSchemas", serde_json::Value::Null).expect("call graphSchemas");
    assert_eq!(schemas["failures"], json!([]));
    assert_eq!(schemas["schemas"][0]["domain"], json!(domain));
    assert_eq!(
        schemas["schemas"][0]["capabilities"],
        json!("VARIABLES | SUBGRAPH_INTERFACE")
    );

    let graph_id = uuid::Uuid::new_v4();
    let node_id = uuid::Uuid::new_v4();
    let document = json!({
        "format_version": 0,
        "id": graph_id,
        "domain": domain,
        "domain_version": 0,
        "settings": {},
        "nodes": [{
            "id": node_id,
            "kind": "acacia.editor_host_fixture.graph.node",
            "kind_version": 0,
            "position": [1.0, 2.0],
            "properties": {},
            "ports": [],
            "extensions": {}
        }],
        "edges": [],
        "variables": [],
        "groups": [],
        "notes": [],
        "extensions": {}
    });

    let actions = call_graph(
        "graphContextActions",
        json!({
            "domain": domain,
            "graph": document,
            "target": { "canvas": { "position": [0.0, 0.0] } }
        }),
    )
    .expect("call graphContextActions");
    assert_eq!(actions[0]["id"], json!("fixture.action.ping"));

    let outcome = call_graph(
        "graphExecuteContextAction",
        json!({
            "domain": domain,
            "graph": document,
            "action": "fixture.action.ping",
            "target": { "node": node_id }
        }),
    )
    .expect("call graphExecuteContextAction");
    assert_eq!(outcome["message"], json!("managed-pong"));

    let search = call_graph(
        "graphSearchEntries",
        json!({
            "domain": domain,
            "graph": document,
            "query": "dyn"
        }),
    )
    .expect("call graphSearchEntries");
    assert_eq!(
        search[0]["reference"],
        json!("acacia.editor_host_fixture.graph.dynamic")
    );

    let live_adapters = call_graph("graphLiveAdapters", serde_json::Value::Null).expect("call graphLiveAdapters");
    assert_eq!(live_adapters["failures"], json!([]));
    assert_eq!(
        live_adapters["adapters"][0]["inspectionDomain"],
        json!("acacia.editor_host_fixture.live")
    );

    let entity_id = uuid::Uuid::new_v4();
    let live_reading = call_graph(
        "graphLiveMapSnapshot",
        json!({
            "domain": domain,
            "assetId": acacia_core::AssetId::new(),
            "document": document,
            "snapshot": {
                "session": uuid::Uuid::new_v4(),
                "domain": "acacia.editor_host_fixture.live",
                "frame": 42,
                "records": [{
                    "entity": entity_id,
                    "graph_revision": { "graph": graph_id, "revision": 3 },
                    "payload": [9, 8, 7, 6]
                }]
            }
        }),
    )
    .expect("call graphLiveMapSnapshot");
    assert_eq!(live_reading["targets"][0]["entity"], json!(entity_id));
    assert_eq!(
        live_reading["targets"][0]["nodes"][node_id.to_string()]["status"],
        json!("active")
    );
    assert_eq!(
        live_reading["targets"][0]["nodes"][node_id.to_string()]["value"],
        json!("bytes:4")
    );

    let preview_providers =
        call_graph("graphNodePreviewProviders", serde_json::Value::Null).expect("call graphNodePreviewProviders");
    assert_eq!(preview_providers["failures"], json!([]));
    assert_eq!(preview_providers["providers"][0]["domain"], json!(domain));

    let preview = call_graph(
        "graphNodePreview",
        json!({
            "domain": domain,
            "request": {
                "session": uuid::Uuid::new_v4(),
                "asset_id": acacia_core::AssetId::new(),
                "node": node_id,
                "node_kind": "acacia.editor_host_fixture.graph.node"
            }
        }),
    )
    .expect("call graphNodePreview");
    assert_eq!(preview["node"], json!(node_id));
    assert_eq!(preview["payload"]["kind"], json!("rgba8"));
    assert_eq!(preview["payload"]["width"], json!(1));
    assert_eq!(preview["payload"]["height"], json!(1));
    assert_eq!(preview["payload"]["pixels"], json!([12, 34, 56, 255]));

    thread.stop().unwrap();
}
