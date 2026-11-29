//! The Animation Inspector in the editor. Its window opens on the document the graph package
//! embeds, and what it reads and does runs here against real sources: a preview of a graph this
//! project imported, and the compiled child running a world that holds it. Either way the routes
//! the window uses answer, dispatched as its editor context dispatches them.

use acacia_graph_editor::session::GraphEditing;
use std::collections::BTreeSet;
use std::path::Path;
use std::time::{Duration, Instant};

use acacia_animation3d::clip::AnimationClip3D;
use acacia_animation3d::graph::authoring::{
    AnimationGraphDescriptorKeys as Keys, compile_authored_animation_graph,
};
use acacia_animation3d::inspection::AnimationEntryTarget;
use acacia_animation3d::skeleton::Skeleton;
use acacia_core::{Asset, AssetId};
use acacia_editor::host::EditorHost;
use acacia_editor::session::EditorSession;
use acacia_editor_protocol::{EditorHostRequest, EditorHostValue};
use acacia_graph::{GraphElementId, GraphSourceDocument};
use acacia_graph_editor::{AnimationInspection, AnimationRow, EntrySelection};
use serde_json::Value;

use super::graph_schemas::{GRAPH_EDITOR, services};
use crate::rig;
use acacia_editor_host::editor_services::fixture::{
    install_linked_editors, update_extension_windows,
};

#[path = "../../../../acacia-animation3d-editor/src/tests/session/animation_graph_fixture.rs"]
mod graph_fixture;
#[cfg(feature = "inspection-test-support")]
mod play;

use graph_fixture::{Authored, asset_value, authored_graph, key};

pub(super) const WINDOW: &str = "acacia.animation.inspector";
const DOCUMENT: &str = "package://acacia-graph/animation-inspector.html";
pub(super) const MENU: &str = "menu:Window/Animation Inspector";
pub(super) const NOTHING: &str =
    "Nothing is running. Enter Play, preview the open graph, or show a sprite clip.";
const PACKAGES: [&str; 4] = [
    "acacia-animation2d",
    "acacia-animation3d",
    "acacia-graph",
    "acacia-import-gltf",
];
const GRAPH_PATH: &str = "assets/graphs/walker.acaciadata";

pub(super) fn short(asset: AssetId) -> String {
    asset.to_string().chars().take(8).collect()
}

#[test]
fn the_inspector_opens_on_the_document_its_package_embeds() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("inspector-project");
    let services = services(&project, &PACKAGES);
    install_linked_editors(&services, &project, &[GRAPH_EDITOR]);

    // The editor app decodes the window from the bytes its package embeds.
    acacia_ui_core::CompiledUiDocument::from_bytes(&services.package_asset(DOCUMENT).unwrap())
        .unwrap();

    services.execute_extension_command(MENU).unwrap();
    services.sync_extension_windows();

    assert_eq!(
        services
            .extension_window_content(WINDOW)
            .unwrap()
            .document
            .as_deref(),
        Some(DOCUMENT)
    );
    assert_eq!(services.extension_window_error(WINDOW), None);

    // Its refresh reads the routes from inside the window, with nothing running.
    update_extension_windows(&services, Instant::now());
    update_extension_windows(&services, Instant::now() + Duration::from_secs(1));
    assert_eq!(services.extension_window_error(WINDOW), None);
    services.shutdown_with_host();
}

/// Answer the inspector as the window's editor context does, by dispatching each route.
pub(super) fn routed(
    route: &str,
    arguments: Value,
    session: &mut EditorSession,
) -> Result<Value, String> {
    let Value::Object(fields) = arguments else {
        panic!("route arguments are an object");
    };
    let request = fields
        .into_iter()
        .fold(EditorHostRequest::new(route), |request, (name, value)| {
            request.with_argument(name, EditorHostValue::from_json(value))
        });
    let response = EditorHost::new().dispatch(session, request);
    if let Some(error) = response.error {
        return Err(error.message);
    }
    serde_json::to_value(response.value.unwrap_or(EditorHostValue::Null))
        .map_err(|error| error.to_string())
}

/// A project's rig and the authored graph that plays its clip, both through their real imports.
struct Imported {
    skeleton: AssetId,
    clip: AssetId,
    graph: AssetId,
    authored: Authored,
}

impl Imported {
    fn into(session: &mut EditorSession, project: &Path) -> Self {
        let imported = session
            .project_import_service()
            .unwrap()
            .import_file(&rig::write_rig(&project.join("assets"), "walker", 1.0))
            .unwrap();
        let id_of = |name: &str| {
            let artifacts = imported.artifacts.iter();
            let mut named = artifacts.filter(|artifact| artifact.type_name == name);
            named.next().unwrap().asset_id
        };
        let skeleton = id_of(Skeleton::TYPE_NAME);
        let clip = id_of(AnimationClip3D::TYPE_NAME);
        let authored = authored_graph(skeleton, clip, clip);
        let source = GraphSourceDocument::from_graph(authored.graph.clone()).unwrap();
        let graph = imported_file(session, project, GRAPH_PATH, source.source_bytes());
        Self {
            skeleton,
            clip,
            graph,
            authored,
        }
    }

    /// The node `row` leads to, as the document that made what ran says it.
    fn node_of(&self, row: &AnimationRow) -> GraphElementId {
        let Some(AnimationEntryTarget::Node { node, .. }) = row.target() else {
            panic!("{} leads to no node", row.text);
        };
        let compiled = compile_authored_animation_graph(&self.authored.graph);
        GraphElementId::Node(compiled.ok().unwrap().source_node(node).unwrap())
    }
}

fn imported_file(
    session: &mut EditorSession,
    project: &Path,
    path: &str,
    source: impl AsRef<[u8]>,
) -> AssetId {
    let file = project.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, source).unwrap();
    let import = session.import_asset(path);
    assert!(import.is_success(), "{import:?}");
    let assets = session.snapshot().assets;
    let asset = assets.iter().find(|asset| asset.path == path).unwrap();
    asset.id.parse().unwrap()
}

pub(super) fn row<'a>(rows: &'a [AnimationRow], holding: &str) -> &'a AnimationRow {
    rows.iter()
        .find(|row| row.text.contains(holding))
        .unwrap_or_else(|| {
            panic!(
                "no row holding {holding:?} in {:#?}",
                rows.iter().map(|row| &row.text).collect::<Vec<_>>()
            )
        })
}

#[test]
fn a_preview_answers_the_inspector_and_its_rows_lead_to_what_was_authored() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("previewed-project");
    let services = services(&project, &PACKAGES);
    let imported = Imported::into(&mut services.session().borrow_mut(), &project);
    let routes = |route: &str, arguments: Value| {
        routed(route, arguments, &mut services.session().borrow_mut())
    };
    let selection = || {
        let snapshot = services
            .session()
            .borrow()
            .graphs()
            .graph_snapshot()
            .unwrap();
        snapshot.view.selection
    };
    let selected_asset = || services.session().borrow().snapshot().selected_asset_id;

    let mut inspection = AnimationInspection::default();
    inspection.refresh(&routes).unwrap();
    assert_eq!(inspection.status(), NOTHING);

    // With no graph open there is nothing to preview, and the window says so.
    inspection.open_preview(&routes).unwrap();
    assert_eq!(inspection.status(), NOTHING);
    assert_eq!(inspection.notice(), "no Graph asset is open to preview");

    let opened = services
        .session()
        .borrow_mut()
        .graphs_mut()
        .open_graph_asset(&imported.graph.to_string());
    assert!(opened.is_success(), "{opened:?}");
    inspection.open_preview(&routes).unwrap();
    assert_eq!(inspection.notice(), "");
    assert!(inspection.status().starts_with("Previewing"));
    assert!(inspection.playback().is_empty(), "nothing was asked for");

    // It moves when the window steps it, and plays what the window offers.
    inspection.step_preview(0.125, &routes).unwrap();
    let states: Vec<_> = inspection
        .preview_states()
        .iter()
        .map(|state| state.text.as_str())
        .collect();
    assert_eq!(states, ["Play Idle", "Play Jump"]);
    row(inspection.pose_graph(), ": Idle at");
    row(inspection.blending(), "weight 1.00");

    inspection.play_preview_state(1, &routes).unwrap();
    inspection.step_preview(0.125, &routes).unwrap();
    assert_eq!(inspection.notice(), "");

    let clip = short(imported.clip);
    let playback = row(inspection.playback(), &clip).clone();
    assert!(
        playback.text.contains("0.13s") || playback.text.contains("0.12s"),
        "{}",
        playback.text
    );
    row(inspection.blending(), ": Idle to Jump 50%");
    row(inspection.pose_graph(), "speed 1.00, LOD 0");
    row(
        inspection.history(),
        &format!("started handle 1, owner 0, {clip}"),
    );
    row(inspection.history(), ": Idle to Jump");

    // Selecting a row stands the graph view where it was authored.
    assert_eq!(
        inspection.select(&playback, &routes),
        Ok(EntrySelection::Shown)
    );
    assert_eq!(
        selection(),
        BTreeSet::from([GraphElementId::Node(imported.authored.jump)])
    );
    let node = row(inspection.pose_graph(), "node ").clone();
    assert_eq!(inspection.select(&node, &routes), Ok(EntrySelection::Shown));
    assert_eq!(selection(), BTreeSet::from([imported.node_of(&node)]));

    // A row of nothing authored stays where it is.
    let speed = row(inspection.pose_graph(), "speed ").clone();
    assert_eq!(
        inspection.select(&speed, &routes),
        Ok(EntrySelection::NoTarget)
    );

    // A clip it blends leads to the clip.
    let blended = row(inspection.blending(), &format!("clip {clip}")).clone();
    assert_eq!(
        inspection.select(&blended, &routes),
        Ok(EntrySelection::Shown)
    );
    assert_eq!(selected_asset(), imported.clip.to_string());

    // Going back to a node opens its graph again.
    assert_eq!(inspection.select(&node, &routes), Ok(EntrySelection::Shown));
    assert_eq!(selection(), BTreeSet::from([imported.node_of(&node)]));

    // An edit ends the preview, so what it showed leads nowhere. The window says why.
    let (edited, _) = services
        .session()
        .borrow_mut()
        .graphs_mut()
        .set_graph_node_property(
            imported.authored.jump,
            key(Keys::PROPERTY_CLIP),
            Some(asset_value(imported.skeleton)),
        );
    assert!(edited.is_success(), "{edited:?}");
    assert_eq!(
        inspection.select(&playback, &routes),
        Ok(EntrySelection::OldSession)
    );
    assert_eq!(
        inspection.notice(),
        "This entry is from a session that has ended."
    );
    inspection.refresh(&routes).unwrap();
    assert_eq!(inspection.status(), NOTHING);
    assert!(inspection.playback().is_empty());
}

#[test]
fn closing_the_preview_from_the_inspector_ends_it() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("closed-project");
    let services = services(&project, &PACKAGES);
    let imported = Imported::into(&mut services.session().borrow_mut(), &project);
    let routes = |route: &str, arguments: Value| {
        routed(route, arguments, &mut services.session().borrow_mut())
    };
    let opened = services
        .session()
        .borrow_mut()
        .graphs_mut()
        .open_graph_asset(&imported.graph.to_string());
    assert!(opened.is_success(), "{opened:?}");

    let mut inspection = AnimationInspection::default();
    inspection.open_preview(&routes).unwrap();
    inspection.step_preview(0.125, &routes).unwrap();
    assert!(inspection.status().starts_with("Previewing"));
    let held = row(inspection.pose_graph(), "node ").clone();

    inspection.close_preview(&routes).unwrap();

    assert_eq!(inspection.status(), NOTHING);
    assert_eq!(
        inspection.select(&held, &routes),
        Ok(EntrySelection::OldSession)
    );
    assert!(services.session().borrow().preview_owners().is_empty());

    // Another preview of the same graph is not the one the row was read from.
    inspection.open_preview(&routes).unwrap();
    assert!(inspection.status().starts_with("Previewing"));
    assert_eq!(
        inspection.select(&held, &routes),
        Ok(EntrySelection::OldSession)
    );
}

#[cfg(any(feature = "inspection-test-support", feature = "acacia-behavior"))]
pub(super) fn play_child() -> std::path::PathBuf {
    let child = std::env::var_os("ACACIA_PLAY_CHILD_PATH")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../target/acacia-dev/play-child-fixture/debug/acacia-play-child")
        });
    assert!(
        child.is_file(),
        "stage the compiled play child at {child:?}"
    );
    child
}
