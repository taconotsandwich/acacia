//! The Animation Inspector in the editor. Its window opens on the document the graph package
//! embeds, and what it reads and does runs here against real sources: a preview of a graph this
//! project imported, and the compiled child running a world that holds it. Either way the routes
//! the window uses answer, dispatched as its editor context dispatches them.

use std::collections::BTreeSet;
use std::path::Path;
use std::time::{Duration, Instant};

use acacia_animation3d::clip::AnimationClip3D;
use acacia_animation3d::graph::authoring::{
    AnimationGraphDescriptorKeys as Keys, compile_authored_animation_graph,
};
use acacia_animation3d::inspection::AnimationEntryTarget;
use acacia_animation3d::skeleton::Skeleton;
use acacia_api_desc::{DescriptorKey, FieldId};
use acacia_binary::{Table, Value as Binary};
use acacia_core::{Asset, AssetId};
use acacia_editor::host::EditorHost;
use acacia_editor::play::backend_contract::{minimal_node, minimal_world};
use acacia_editor::play::ipc_backend::IpcPlayBackend;
use acacia_editor::session::EditorSession;
use acacia_editor_protocol::{EditorHostRequest, EditorHostValue};
use acacia_editor_rs::Value;
use acacia_graph::{GraphDocument, GraphElementId, GraphSourceDocument};
use acacia_graph_editor::{AnimationInspection, AnimationRow, EntrySelection};
use acacia_node::file::{NodeData, NodeFile};
use uuid::Uuid;

use super::graph_schema_tests::{GRAPH_EDITOR, install, project_session, services};

#[path = "../../../../acacia-editor/src/tests/session/animation_graph_fixture.rs"]
mod graph_fixture;
#[path = "../../../../acacia-editor/src/tests/project/retarget/transaction/fixture.rs"]
pub(super) mod rig;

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
const SPRITE_SHEET_PATH: &str = "assets/clips/blink.png";
const SPRITE_CLIP_PATH: &str = "assets/clips/blink.acaciadata";
const WORLD_PATH: &str = "assets/worlds/walking.acacia";
/// A child can take this long to load what its world names.
const CHILD_TIMEOUT: Duration = Duration::from_secs(120);

pub(super) fn short(asset: AssetId) -> String {
    asset.to_string().chars().take(8).collect()
}

#[test]
fn the_inspector_opens_on_the_document_its_package_embeds() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("inspector-project");
    let services = services(&project, &PACKAGES);
    install(&services, &project, &[GRAPH_EDITOR]);

    assert!(
        services
            .load_window_document(DOCUMENT, None)
            .unwrap()
            .is_some()
    );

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
    services.update_extension_windows(Instant::now());
    services.update_extension_windows(Instant::now() + Duration::from_secs(1));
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
        let snapshot = services.session().borrow().graph_snapshot().unwrap();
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
    let (edited, _) = services.session().borrow_mut().set_graph_node_property(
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

fn component(key: &str, fields: &[(&str, Binary)]) -> (String, Binary) {
    let key = DescriptorKey::new(key).unwrap();
    let mut encoded = Table::new();
    for (field, value) in fields {
        encoded.insert(
            FieldId::from_component_field(&key, field).to_string(),
            value.clone(),
        );
    }
    let mut payload = Table::new();
    payload.insert(
        acacia_node::file::COMPONENT_FIELDS_FIELD.to_string(),
        Binary::Table(encoded),
    );
    (key.descriptor_id().to_string(), Binary::Table(payload))
}

/// A world holding a walker on the authored graph and a sprite on the clip.
fn write_world(project: &Path, imported: &Imported, sprite_clip: AssetId) -> (Uuid, Uuid) {
    let walker = Uuid::new_v4();
    let sprite = Uuid::new_v4();
    let walker_components: Table = [
        component(
            "acacia.animation.SkeletonRef",
            &[("Skeleton", Binary::String(imported.skeleton.to_string()))],
        ),
        component(
            "acacia.animation.Animator3D",
            &[
                ("Graph", Binary::String(imported.graph.to_string())),
                ("Speed", Binary::Float(1.0)),
                ("LodLevel", Binary::Integer(0)),
            ],
        ),
        component(
            "acacia.animation.PoseOutput",
            &[("BoneCount", Binary::Integer(2))],
        ),
        component(
            "acacia.animation.SkinningData",
            &[("BoneCount", Binary::Integer(2))],
        ),
    ]
    .into_iter()
    .collect();
    let sprite_components: Table = [component(
        "acacia.animation.Animator2D",
        &[
            ("Clip", Binary::String(sprite_clip.to_string())),
            ("Speed", Binary::Float(1.0)),
        ],
    )]
    .into_iter()
    .collect();
    let world = NodeFile {
        nodes: vec![
            NodeData {
                id: walker,
                name: "Walker".into(),
                order: 0,
                dimension: Some("3d".into()),
                components: walker_components,
                ..minimal_node()
            },
            NodeData {
                id: sprite,
                name: "Sprite".into(),
                order: 1,
                dimension: Some("2d".into()),
                components: sprite_components,
                ..minimal_node()
            },
        ],
        ..minimal_world()
    };
    let path = project.join(WORLD_PATH);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, acacia_node::to_toml_string(&world).unwrap()).unwrap();
    (walker, sprite)
}

/// One frame of a sheet imported as a sprite, in a clip that names it.
fn imported_sprite_clip(session: &mut EditorSession, project: &Path) -> AssetId {
    let mut sheet = std::io::Cursor::new(Vec::new());
    image::RgbaImage::new(2, 2)
        .write_to(&mut sheet, image::ImageFormat::Png)
        .unwrap();
    let sheet_id = imported_file(session, project, SPRITE_SHEET_PATH, sheet.into_inner());
    let edited = session.set_asset_field(&sheet_id.to_string(), "/asset_kind", "sprite");
    assert!(edited.is_success(), "{edited:?}");
    let sprite = session
        .snapshot()
        .assets
        .iter()
        .find(|asset| {
            asset
                .path
                .starts_with(&format!("{SPRITE_SHEET_PATH}#sprite"))
        })
        .unwrap_or_else(|| panic!("the sheet made no sprite"))
        .path
        .clone();
    imported_file(
        session,
        project,
        SPRITE_CLIP_PATH,
        format!(
            r#"
type = "acacia.animation2d.spriteanimationclip"
schema = "acacia.sprite_animation_clip"
repeat_count = 0
direction = "forward"

[[frames]]
sprite = "project://{sprite}"
duration = 0.125
"#
        ),
    )
}

fn graph_of(session: &EditorSession) -> GraphDocument {
    session.graph_snapshot().unwrap().document
}

/// With no script in this world nothing asks an animator to play, so the child's Playback rows are
/// the sprite's. A 3D playback a game starts is read in `acacia-play-child`'s integration tests.
#[test]
fn a_compiled_child_answers_the_inspector_and_its_rows_lead_to_what_was_authored() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("playing-project");
    let session = project_session(&project, &PACKAGES);
    acacia_gpu_test_support::play_project_on_linked_gpu(&project);
    // Only the child draws: the editor's own renderers would compile their pipelines for nothing.
    let services = crate::startup::tests::services_without_gpu(session);
    let (imported, sprite_clip) = {
        let mut session = services.session().borrow_mut();
        let imported = Imported::into(&mut session, &project);
        let sprite_clip = imported_sprite_clip(&mut session, &project);
        write_world(&project, &imported, sprite_clip);
        let opened = session.open_world(WORLD_PATH);
        assert!(opened.is_success(), "{opened:?}");
        session
            .install_play_backend(
                IpcPlayBackend::spawn_with_timeout(&play_child(), CHILD_TIMEOUT).unwrap(),
            )
            .unwrap();
        session.enter_play_mode().unwrap();
        session.pause_play_mode().unwrap();
        (imported, sprite_clip)
    };
    let routes = |route: &str, arguments: Value| {
        routed(route, arguments, &mut services.session().borrow_mut())
    };
    let selection = || {
        let snapshot = services.session().borrow().graph_snapshot().unwrap();
        snapshot.view.selection
    };
    let selected_asset = || services.session().borrow().snapshot().selected_asset_id;

    // The child loads what its world names as frames run.
    let mut inspection = AnimationInspection::default();
    let deadline = Instant::now() + CHILD_TIMEOUT;
    while inspection
        .pose_graph()
        .iter()
        .all(|row| !row.text.contains("node "))
        || inspection.playback().is_empty()
    {
        assert!(
            Instant::now() < deadline,
            "the child never answered: {} {} {:?}",
            inspection.status(),
            inspection.notice(),
            inspection
                .pose_graph()
                .iter()
                .map(|row| &row.text)
                .collect::<Vec<_>>()
        );
        services.session().borrow_mut().step_play_mode(1).unwrap();
        inspection.refresh(&routes).unwrap();
    }
    assert!(
        inspection.status().starts_with("Playing"),
        "{}",
        inspection.status()
    );
    assert_eq!(inspection.notice(), "");
    assert!(inspection.preview_states().is_empty());

    // A sprite's Playback row and its start, an animator's Blending and Pose graph rows.
    let sprite = row(inspection.playback(), &short(sprite_clip)).clone();
    assert_eq!(
        sprite.target(),
        Some(AnimationEntryTarget::Asset(sprite_clip))
    );
    row(
        inspection.history(),
        &format!("started handle 0, owner 0, {}", short(sprite_clip)),
    );
    let blended = row(
        inspection.blending(),
        &format!("clip {}", short(imported.clip)),
    )
    .clone();
    assert!(blended.text.contains("weight 1.00"), "{}", blended.text);
    row(inspection.pose_graph(), ": Idle at");
    row(inspection.pose_graph(), "speed 1.00, LOD 0");

    // Selecting a row of the child stands the view on the authored node, or selects the asset.
    let node = row(inspection.pose_graph(), "node ").clone();
    assert_eq!(inspection.select(&node, &routes), Ok(EntrySelection::Shown));
    assert_eq!(selection(), BTreeSet::from([imported.node_of(&node)]));
    assert_eq!(
        graph_of(&services.session().borrow()).id,
        imported.authored.graph.id
    );
    assert_eq!(
        inspection.select(&sprite, &routes),
        Ok(EntrySelection::Shown)
    );
    assert_eq!(selected_asset(), sprite_clip.to_string());
    assert_eq!(
        inspection.select(&blended, &routes),
        Ok(EntrySelection::Shown)
    );
    assert_eq!(selected_asset(), imported.clip.to_string());
    assert_eq!(inspection.select(&node, &routes), Ok(EntrySelection::Shown));
    assert_eq!(selection(), BTreeSet::from([imported.node_of(&node)]));

    // Editing the authored graph leaves the running revision behind: its node is refused, and
    // the asset row still leads to its asset.
    let (edited, _) = services.session().borrow_mut().set_graph_node_property(
        imported.authored.jump,
        key(Keys::PROPERTY_CLIP),
        Some(asset_value(imported.skeleton)),
    );
    assert!(edited.is_success(), "{edited:?}");
    assert_eq!(
        inspection.select(&node, &routes),
        Ok(EntrySelection::OldRevision)
    );
    assert_eq!(
        inspection.notice(),
        "This entry is from an older revision of its graph. Run it again to see the current one."
    );

    // A preview waits for the game to end, and the window says so.
    inspection.open_preview(&routes).unwrap();
    assert!(
        inspection.status().starts_with("Playing"),
        "{}",
        inspection.status()
    );
    assert_eq!(inspection.notice(), "a preview cannot open while Play runs");

    assert_eq!(
        inspection.select(&sprite, &routes),
        Ok(EntrySelection::Shown)
    );

    // What a game showed ends with it.
    let exited = services.session().borrow_mut().exit_play_mode().unwrap();
    assert!(exited.is_success(), "{exited:?}");
    assert_eq!(
        inspection.select(&sprite, &routes),
        Ok(EntrySelection::OldSession)
    );
    inspection.refresh(&routes).unwrap();
    assert_eq!(inspection.status(), NOTHING);
    assert_eq!(inspection.notice(), "");
    assert!(inspection.blending().is_empty());
}
