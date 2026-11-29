//! The compiled child running a world that holds the imported graph. It plays on the linked GPU,
//! so it builds with the inspection test support its step enables, as `inspection`'s sessions do.

use acacia_graph_editor::session::GraphEditing;
use std::collections::BTreeSet;
use std::path::Path;
use std::time::{Duration, Instant};

use acacia_animation3d::graph::authoring::AnimationGraphDescriptorKeys as Keys;
use acacia_animation3d::inspection::AnimationEntryTarget;
use acacia_api_desc::{DescriptorKey, FieldId};
use acacia_binary::{Table, Value as Binary};
use acacia_core::AssetId;
use acacia_editor::play::backend_contract::{minimal_node, minimal_world};
use acacia_editor::play::ipc_backend::IpcPlayBackend;
use acacia_editor::session::EditorSession;
use acacia_graph::GraphDocument;
use acacia_graph_editor::{AnimationInspection, EntrySelection};
use acacia_node::file::{NodeData, NodeFile};
use serde_json::Value;
use uuid::Uuid;

use super::super::graph_schemas::services;
use super::graph_fixture::{asset_value, key};
use super::{Imported, NOTHING, PACKAGES, imported_file, play_child, routed, row, short};

const SPRITE_SHEET_PATH: &str = "assets/clips/blink.png";
const SPRITE_CLIP_PATH: &str = "assets/clips/blink.acaciadata";
const WORLD_PATH: &str = "assets/worlds/walking.acacia";
/// A child can take this long to load what its world names.
const CHILD_TIMEOUT: Duration = Duration::from_secs(120);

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
    session.graphs().graph_snapshot().unwrap().document
}

/// With no script in this world nothing asks an animator to play, so the child's Playback rows are
/// the sprite's. A 3D playback a game starts is read in `acacia-play-child`'s integration tests.
#[test]
fn a_compiled_child_answers_the_inspector_and_its_rows_lead_to_what_was_authored() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("playing-project");
    let services = services(&project, &PACKAGES);
    acacia_gpu_test_support::play_project_on_linked_gpu(&project);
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
        let snapshot = services
            .session()
            .borrow()
            .graphs()
            .graph_snapshot()
            .unwrap();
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
