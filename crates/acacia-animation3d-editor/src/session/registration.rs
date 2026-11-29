//! The animation package's file facts and new assets.

use acacia_editor::host::command_response;
use acacia_editor::host::route_args::{request_number, string_arg};
use acacia_editor::package::{FileFact, FileFactsProvider, NewAssetProvider};
use acacia_editor::session::{EditorCommandResult, EditorSession};
use acacia_editor::state::{
    AnimationPanelView, ClipSourceView, EditorPanelSnapshot, SkeletonInspectionView,
};
use acacia_editor_protocol::{EditorHostRequest, EditorHostResponse, EditorHostValue};

use crate::project;

use super::AnimationEditing;
#[cfg(feature = "animation2d")]
use super::SpriteFrames;

const PACKAGE: &str = "acacia-animation3d";

/// What the Animation panel, the clip source row and the skeleton views
/// read from the selected asset's source and imported files. The session
/// reads them here, where it can reach the project, so the panels read
/// strict context data straight off the snapshot.
struct AnimationFacts {
    animation_panel: Option<AnimationPanelView>,
    clip_source: Option<ClipSourceView>,
    skeleton_inspection: Option<SkeletonInspectionView>,
    inspector_skeleton_inspection: Option<SkeletonInspectionView>,
}

impl FileFact for AnimationFacts {
    fn fill(self: Box<Self>, snapshot: &mut EditorPanelSnapshot) {
        let Self {
            animation_panel,
            clip_source,
            skeleton_inspection,
            inspector_skeleton_inspection,
        } = *self;
        snapshot.animation_panel = animation_panel;
        snapshot.clip_source = clip_source;
        snapshot.skeleton_inspection = skeleton_inspection;
        snapshot.inspector_skeleton_inspection = inspector_skeleton_inspection;
    }
}

const ANIMATION_FACTS: FileFactsProvider = FileFactsProvider {
    package: PACKAGE,
    read: read_animation_facts,
    of: published_animation_facts,
};

fn read_animation_facts(session: &EditorSession) -> Option<Box<dyn FileFact>> {
    let state = session.editor_state();
    let service = session.project_import_service();
    let target = service
        .as_ref()
        .map(|service| service.target())
        .map_err(|error| error.to_string());
    let clip_source = target
        .as_ref()
        .ok()
        .and_then(|target| project::selected_clip_source(state, target));
    let skeleton_inspection = project::selected_skeleton_view(state, target.clone());
    let inspector_skeleton_inspection = state.inspector_asset_id().and_then(|id| {
        if state.selected_asset().is_some_and(|asset| asset.id == id) {
            skeleton_inspection.clone()
        } else {
            project::skeleton_view_for_asset(state, &id, target)
        }
    });
    Some(Box::new(AnimationFacts {
        animation_panel: project::selected_animation_view(state),
        clip_source,
        skeleton_inspection,
        inspector_skeleton_inspection,
    }))
}

fn published_animation_facts(snapshot: &EditorPanelSnapshot) -> Option<Box<dyn FileFact>> {
    Some(Box::new(AnimationFacts {
        animation_panel: snapshot.animation_panel.clone(),
        clip_source: snapshot.clip_source.clone(),
        skeleton_inspection: snapshot.skeleton_inspection.clone(),
        inspector_skeleton_inspection: snapshot.inspector_skeleton_inspection.clone(),
    }))
}

/// An animation clip from the asset browser, or from its create route.
const NEW_ANIMATION_CLIP: NewAssetProvider = NewAssetProvider {
    package: PACKAGE,
    kind: "animation-clip",
    create: create_animation_clip,
    create_route: Some(create_animation_clip_route),
};

fn create_animation_clip(
    session: &mut EditorSession,
    name: &str,
) -> (EditorCommandResult, Option<String>) {
    session.create_animation_clip(name, 1.0, 30.0)
}

fn create_animation_clip_route(
    session: &mut EditorSession,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    let name = match string_arg(request, "name") {
        Ok(name) => name,
        Err(response) => return response,
    };
    let duration = request_number(request, "duration").unwrap_or(1.0) as f32;
    let sample_rate = request_number(request, "sampleRate").unwrap_or(30.0) as f32;
    let (result, path) = session.create_animation_clip(&name, duration, sample_rate);
    command_response(result, path.map(EditorHostValue::String))
}

/// A sprite clip from the asset browser; sprite clips have no create route.
#[cfg(feature = "animation2d")]
const NEW_SPRITE_CLIP: NewAssetProvider = NewAssetProvider {
    package: PACKAGE,
    kind: "sprite-clip",
    create: create_sprite_clip,
    create_route: None,
};

#[cfg(feature = "animation2d")]
fn create_sprite_clip(
    session: &mut EditorSession,
    name: &str,
) -> (EditorCommandResult, Option<String>) {
    session.create_sprite_clip(name)
}

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(ANIMATION_FACTS);
    registry.add(NEW_ANIMATION_CLIP);
    #[cfg(feature = "animation2d")]
    registry.add(NEW_SPRITE_CLIP);
}
