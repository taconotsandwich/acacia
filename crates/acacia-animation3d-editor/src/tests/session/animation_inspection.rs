//! A reading of what animators are doing: from a graph previewed through the real
//! runtime out of its real import, and from a running game behind a backend. One
//! that outlived its source, or a node of a revision the document has moved on
//! from, stops here.

use acacia_animation3d::graph::authoring::{
    AnimationGraphDescriptorKeys as Keys, compile_authored_animation_graph,
};
use acacia_animation3d::graph::eval::{PlayStateOptions, StateTarget};
use acacia_animation3d::inspection::{AnimationEntryTarget, AnimationPreviewError};
use acacia_core::playback::{PlaybackHistoryEvent, PlaybackOwner, PlaybackPhase, PlaybackResult};
use acacia_core::{Asset, AssetId};
use acacia_graph::{GraphElementId, GraphSourceDocument};
#[cfg(feature = "graph")]
use acacia_graph_editor::session::GraphEditing;

use crate::retarget_authoring::{AnimationClip3D, Skeleton};

use super::*;
use crate::test_rig as rig;

#[path = "animation_graph_fixture.rs"]
mod graph_fixture;
#[path = "animation_inspection_play.rs"]
mod play;

use graph_fixture::{Authored, asset_value, authored_graph, key};

const GRAPH_PATH: &str = "assets/graphs/walker.acaciadata";
/// Short enough that nothing reaches the end of the one-second clip.
const DT: f32 = 0.125;

/// A project holding an imported rig and an imported graph that plays its clip.
struct AnimatedProject {
    temp: tempfile::TempDir,
    root: std::path::PathBuf,
    session: EditorSession,
    skeleton: AssetId,
    clip: AssetId,
    graph: AssetId,
    authored: Authored,
}

impl AnimatedProject {
    fn new() -> Self {
        crate::initialize_editor_registry();
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("project");
        let (mut session, _) = EditorSession::create_project(&root, None).unwrap();
        enable_test_engine_package(&root, "acacia-animation3d");
        enable_test_engine_package(&root, "acacia-import-gltf");
        enable_test_engine_package(&root, "acacia-graph");
        session.reload_packages().unwrap();
        let imported = session
            .project_import_service()
            .unwrap()
            .import_file(&rig::write_rig(&root.join("assets"), "walker", 1.0))
            .unwrap();
        let id_of = |name: &str| {
            let artifacts = imported.artifacts.iter();
            let mut named = artifacts.filter(|artifact| artifact.type_name == name);
            named.next().unwrap().asset_id
        };
        let skeleton = id_of(Skeleton::TYPE_NAME);
        let clip = id_of(AnimationClip3D::TYPE_NAME);
        let authored = authored_graph(skeleton, clip, clip);
        std::fs::create_dir_all(root.join("assets/graphs")).unwrap();
        let source = GraphSourceDocument::from_graph(authored.graph.clone()).unwrap();
        std::fs::write(root.join(GRAPH_PATH), source.source_bytes()).unwrap();
        let import = session.import_asset(GRAPH_PATH);
        assert!(import.is_success(), "{import:?}");
        let assets = session.snapshot().assets;
        let graph = assets
            .iter()
            .find(|asset| asset.path == GRAPH_PATH)
            .unwrap();
        let graph = graph.id.parse().unwrap();
        Self {
            temp,
            root,
            session,
            skeleton,
            clip,
            graph,
            authored,
        }
    }

    fn revision(&self) -> u64 {
        let compiled = compile_authored_animation_graph(&self.authored.graph);
        compiled.ok().unwrap().graph.revision().unwrap()
    }

    fn open(&mut self) -> AnimationInspectionSource {
        let owner = self.session.open_animator_preview(self.graph).unwrap();
        AnimationInspectionSource::Preview(owner)
    }

    /// A preview that has run a frame, and what it says.
    fn running(&mut self) -> (AnimationInspectionSource, InspectedAnimator) {
        let source = self.open();
        self.session.step_animator_preview(DT).unwrap();
        let mut reading = self.session.inspect_animation(source).unwrap();
        assert_eq!(reading.animators.len(), 1);
        (source, reading.animators.remove(0))
    }

    /// The same graph with Jump playing `clip`, as a change to the source file.
    fn rewrite_source(&self, clip: AssetId) {
        let mut edited = self.authored.graph.clone();
        let jump = edited
            .nodes
            .iter_mut()
            .find(|node| node.id == self.authored.jump)
            .unwrap();
        jump.properties
            .insert(key(Keys::PROPERTY_CLIP), asset_value(clip));
        let source = GraphSourceDocument::from_graph(edited).unwrap();
        std::fs::write(self.root.join(GRAPH_PATH), source.source_bytes()).unwrap();
    }

    fn selected_elements(&self) -> Vec<GraphElementId> {
        let view = self.session.graphs().graph_snapshot().unwrap().view;
        view.selection.into_iter().collect()
    }
}

fn start_jump(
    project: &mut AnimatedProject,
    channel: u32,
) -> acacia_core::playback::PlaybackHandle {
    project
        .session
        .drive_animator_preview(|animator| {
            animator.play_state(
                StateTarget { channel, state: 1 },
                PlayStateOptions {
                    fade: 0.0,
                    owner: PlaybackOwner::NONE,
                    ..PlayStateOptions::default()
                },
            )
        })
        .unwrap()
}

#[test]
fn a_preview_reads_the_graph_it_loaded_from_its_import() {
    let mut project = AnimatedProject::new();
    let (source, animator) = project.running();

    let inspection = &animator.inspection;
    assert_eq!(inspection.graph, project.graph);
    assert_eq!(
        inspection.graph_revision,
        Some(project.revision()),
        "what ran is the document, compiled"
    );
    let clips = &inspection.blending.clips;
    assert_eq!(clips.len(), 1, "{clips:?}");
    assert_eq!(clips[0].clip, project.clip);
    assert_eq!(clips[0].weight, 1.0);
    assert_eq!(clips[0].time, DT);
    let channels = &inspection.pose_graph.channels;
    assert_eq!(channels[0].state_name, "Idle");
    assert!(!inspection.pose_graph.active_nodes.is_empty());

    let reading = project.session.inspect_animation(source).unwrap();
    assert_eq!(reading.source, source);
    assert_eq!(reading.frame, 1);
    assert_eq!(
        project.session.animation_inspection_source(),
        Some(source),
        "with no game running, the preview is what there is to read"
    );
}

#[test]
fn a_preview_moves_only_when_it_is_stepped() {
    let mut project = AnimatedProject::new();
    let (source, _) = project.running();
    let first = project.session.inspect_animation(source).unwrap();

    assert_eq!(project.session.inspect_animation(source).unwrap(), first);

    project.session.step_animator_preview(DT).unwrap();
    let second = project.session.inspect_animation(source).unwrap();
    assert_eq!(second.frame, first.frame + 1);
    assert_eq!(
        second.animators[0].inspection.blending.clips[0].time,
        2.0 * DT
    );
}

#[test]
fn a_preview_lists_what_it_was_told_to_play_and_where_it_was_authored() {
    let mut project = AnimatedProject::new();
    let (source, animator) = project.running();
    let channel = animator.inspection.pose_graph.channels[0].channel;

    let handle = start_jump(&mut project, channel);
    project.session.step_animator_preview(DT).unwrap();
    let reading = project.session.inspect_animation(source).unwrap();

    let animator = &reading.animators[0];
    let row = animator.inspection.playbacks.iter();
    let row = row.into_iter().find(|row| row.handle == handle).unwrap();
    assert_eq!(row.asset, Some(project.clip));
    assert_eq!(row.owner, PlaybackOwner::NONE);
    assert_eq!(row.phase, PlaybackPhase::Playing);
    assert_eq!(row.time, Some(DT));
    assert_eq!(row.progress, Some(DT));
    assert!(reading.history.iter().any(|entry| matches!(
        entry.event,
        PlaybackHistoryEvent::Started { handle: started, .. } if started == handle
    )));

    let target = animator.inspection.row_target(row).unwrap();
    let opened = project.session.navigate_animation_entry(source, target);
    assert_eq!(opened, Ok(()));
    assert_eq!(
        project.selected_elements(),
        [GraphElementId::Node(project.authored.jump)],
        "the row leads to the node of the state it plays"
    );
    assert_eq!(
        project.session.snapshot().selected_asset_id,
        project.graph.to_string()
    );
}

#[test]
fn an_asset_entry_selects_the_asset() {
    let mut project = AnimatedProject::new();
    let (source, _) = project.running();

    let reached = project
        .session
        .navigate_animation_entry(source, AnimationEntryTarget::Asset(project.clip));

    assert_eq!(reached, Ok(()));
    assert_eq!(
        project.session.snapshot().selected_asset_id,
        project.clip.to_string()
    );
}

#[test]
fn following_an_asset_entry_out_of_the_graph_leaves_the_preview_running() {
    let mut project = AnimatedProject::new();
    let (source, _) = project.running();
    let opened = project
        .session
        .graphs_mut()
        .open_graph_asset(&project.graph.to_string());
    assert!(opened.is_success(), "{opened:?}");

    let reached = project
        .session
        .navigate_animation_entry(source, AnimationEntryTarget::Asset(project.clip));

    assert_eq!(reached, Ok(()));
    assert!(project.session.graphs().graph_snapshot().is_none());
    assert_eq!(project.session.animation_inspection_source(), Some(source));
    assert!(project.session.inspect_animation(source).is_ok());
}

#[test]
fn a_node_the_document_never_made_leads_nowhere() {
    let mut project = AnimatedProject::new();
    let (source, _) = project.running();
    let target = AnimationEntryTarget::Node {
        graph: project.graph,
        revision: project.revision(),
        node: u32::MAX,
    };

    assert_eq!(
        project.session.navigate_animation_entry(source, target),
        Err(AnimationInspectionError::NodeNotAuthored { node: u32::MAX })
    );
}

#[test]
fn a_closed_preview_cannot_be_read_or_navigated_from() {
    let mut project = AnimatedProject::new();
    let (source, _) = project.running();
    let AnimationInspectionSource::Preview(owner) = source else {
        unreachable!()
    };

    assert!(project.session.close_preview(owner).is_success());

    assert_eq!(
        project.session.inspect_animation(source),
        Err(AnimationInspectionError::StaleSession)
    );
    assert_eq!(
        project
            .session
            .navigate_animation_entry(source, AnimationEntryTarget::Asset(project.clip)),
        Err(AnimationInspectionError::StaleSession)
    );
    assert_eq!(project.session.animation_inspection_source(), None);
    assert_eq!(
        project.session.step_animator_preview(DT),
        Err(AnimationInspectionError::NoPreview)
    );
}

#[test]
fn a_new_preview_replaces_the_open_one() {
    let mut project = AnimatedProject::new();
    let (earlier, _) = project.running();

    let later = project.open();

    assert_ne!(earlier, later);
    assert_eq!(project.session.preview_owners().len(), 1);
    assert_eq!(
        project.session.inspect_animation(earlier),
        Err(AnimationInspectionError::StaleSession)
    );
    assert!(project.session.inspect_animation(later).is_ok());
}

#[test]
fn a_graph_that_cannot_run_leaves_the_open_preview_running() {
    let mut project = AnimatedProject::new();
    let (source, _) = project.running();
    let never_imported = AssetId::new();

    assert_eq!(
        project.session.open_animator_preview(never_imported),
        Err(AnimationInspectionError::Preview(
            AnimationPreviewError::NotImported(never_imported)
        ))
    );

    assert!(project.session.inspect_animation(source).is_ok());
}

#[test]
fn interrupting_a_graph_preview_cancels_what_runs_and_keeps_the_reading() {
    let mut project = AnimatedProject::new();
    let (source, animator) = project.running();
    let channel = animator.inspection.pose_graph.channels[0].channel;
    let handle = start_jump(&mut project, channel);
    project.session.step_animator_preview(DT).unwrap();

    project.session.interrupt_animator_preview().unwrap();

    let reading = project.session.inspect_animation(source).unwrap();
    let rows = &reading.animators[0].inspection.playbacks;
    let row = rows.iter().find(|row| row.handle == handle).unwrap();
    assert_eq!(row.result, PlaybackResult::Cancelled);
}

#[cfg(feature = "animation2d")]
#[test]
fn a_graph_preview_is_read_before_a_sprite_clips_and_closing_it_goes_back() {
    use acacia_editor::session::AssetCreation;

    let mut project = AnimatedProject::new();
    enable_test_engine_package(&project.root, "acacia-animation2d");
    project.session.reload_packages().unwrap();
    let created = project
        .session
        .create_and_select_asset(AssetCreation::SpriteClip);
    assert!(created.is_success(), "{created:?}");
    let stamp = project.session.snapshot().animation_selection.clip_stamp;
    let added = project.session.add_animation_frame(&stamp);
    assert!(added.is_success(), "{added:?}");
    project.session.sync_animation_preview(true);
    let clip_source = project.session.animation_inspection_source().unwrap();

    let graph_source = project.open();
    assert_ne!(graph_source, clip_source);
    assert_eq!(
        project.session.animation_inspection_source(),
        Some(graph_source)
    );
    assert_eq!(
        project.session.inspect_animation(clip_source),
        Err(AnimationInspectionError::StaleSession)
    );

    project.session.close_animator_preview();
    assert_eq!(
        project.session.animation_inspection_source(),
        Some(clip_source)
    );
    assert_eq!(
        project
            .session
            .inspect_animation(clip_source)
            .unwrap()
            .sprites
            .len(),
        1
    );
}

#[test]
fn a_project_switch_ends_a_preview() {
    crate::initialize_editor_registry();
    let mut project = AnimatedProject::new();
    let (source, _) = project.running();
    let other = project.temp.path().join("other");
    EditorSession::create_project(&other, None).unwrap();

    project.session.replace_project(&other).unwrap();

    assert!(project.session.preview_owners().is_empty());
    assert_eq!(
        project.session.inspect_animation(source),
        Err(AnimationInspectionError::StaleSession)
    );
}

#[test]
fn reimporting_the_graph_ends_its_preview() {
    let mut project = AnimatedProject::new();
    let (source, _) = project.running();

    let reimported = project.session.reimport_asset(&project.graph.to_string());

    assert_eq!(
        (
            reimported.is_success(),
            project.session.inspect_animation(source)
        ),
        (true, Err(AnimationInspectionError::StaleSession)),
        "{reimported:?}"
    );
}

#[test]
fn a_source_changed_on_disk_makes_what_the_preview_shows_stale() {
    let mut project = AnimatedProject::new();
    let (source, animator) = project.running();
    let node = animator.inspection.pose_graph.active_nodes[0].source_node;
    let target = animator.inspection.node_target(node).unwrap();
    let ran = project.revision();
    project.rewrite_source(AssetId::new());

    let refused = project.session.inspect_animation(source);

    let Err(AnimationInspectionError::StaleGraph {
        graph,
        inspected,
        authored,
    }) = refused
    else {
        panic!("{refused:?}");
    };
    assert_eq!((graph, inspected), (project.graph, ran));
    assert_ne!(authored, ran);
    assert_eq!(
        project.session.navigate_animation_entry(source, target),
        Err(AnimationInspectionError::StaleGraph {
            graph: project.graph,
            inspected: ran,
            authored,
        })
    );
    assert!(
        project.session.graphs().graph_snapshot().is_none(),
        "a stale node opens nothing"
    );
}

#[test]
fn an_edit_of_the_open_graph_ends_its_preview() {
    let mut project = AnimatedProject::new();
    let (source, _) = project.running();
    let opened = project
        .session
        .graphs_mut()
        .open_graph_asset(&project.graph.to_string());
    assert!(opened.is_success(), "{opened:?}");
    assert!(project.session.inspect_animation(source).is_ok());

    let (edited, _) = project.session.graphs_mut().set_graph_node_property(
        project.authored.jump,
        key(Keys::PROPERTY_CLIP),
        Some(asset_value(project.skeleton)),
    );
    assert!(edited.is_success(), "{edited:?}");

    assert_eq!(
        project.session.inspect_animation(source),
        Err(AnimationInspectionError::StaleSession)
    );
    assert_eq!(project.session.animation_inspection_source(), None);
}

#[test]
fn a_preview_with_no_project_says_so() {
    crate::initialize_editor_registry();
    let mut session = EditorSession::default();
    let refused = session.open_animator_preview(AssetId::new());
    assert_eq!(
        refused,
        Err(AnimationInspectionError::Preview(
            AnimationPreviewError::Mount("no project is open".to_owned())
        ))
    );
}
