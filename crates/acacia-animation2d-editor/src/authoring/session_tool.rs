//! Interactive 2D skeleton/skin/clip authoring session (`PreviewHooks` on
//! [`EditorSession`]) projecting [`SkeletonViewportOverlayState2D`] into
//! [`EditorPanelSnapshot::extensions`], holding the isolated
//! [`SkeletalClipPreview2D`] scrubber, and tracking off-thread sprite mesh bake
//! status, errors, and monotonic state revisions.

use std::collections::HashSet;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Mutex, PoisonError};

use acacia_animation2d::skeleton::{ResolvedAttachment2D, Skeleton2D, SkeletonPose2D, Skin2D, VertexVertices2D};
use acacia_animation2d::tracks::AnimationClip2D;
use acacia_animation2d_import::MeshBakeError;
use acacia_core::AssetId;
use acacia_editor::project::AssetDocument;
use acacia_editor::session::{
    EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession, PreviewDisposition, PreviewEvent,
    PreviewHooks, PreviewSubject,
};
use acacia_editor::state::{EditorPanelSnapshot, EditorState, NodeDimension};
use acacia_import::ProjectImportService;
use glam::{Affine2, Vec2};
use serde::{Deserialize, Serialize};

use crate::overlay_state::{SkeletonAuthoringTarget2D, SkeletonStrokeMode2D, SkeletonViewportOverlayState2D};

use super::async_bake::MeshBakeJobOutcome2D;
use super::clip_keys::{ClipChannelDescriptor2D, SkeletalClipPreview2D, inspect_clip_2d_channels};
use super::imported::{attachment_vertices, read_imported_clip_2d, read_imported_skeleton_2d, read_imported_skin_2d};
use super::{ANIMATION_CLIP_2D_TYPE, SKELETON_2D_TYPE, SKIN_2D_TYPE};

const REFRESH: &[EditorRefreshHint] = &[
    EditorRefreshHint::Inspector,
    EditorRefreshHint::World,
    EditorRefreshHint::Console,
];

/// Interactive World View tool mode selected in the 2D Skeleton Authoring window.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthoringToolMode2D {
    #[default]
    Inspect,
    BoneMove,
    WeightBrush,
    FfdDrag,
}

impl AuthoringToolMode2D {
    pub fn from_name(name: &str) -> Result<Self, String> {
        match name.trim().to_ascii_lowercase().as_str() {
            "inspect" | "none" => Ok(Self::Inspect),
            "bone_move" | "bone" => Ok(Self::BoneMove),
            "weight_brush" | "weight" => Ok(Self::WeightBrush),
            "ffd_drag" | "ffd" => Ok(Self::FfdDrag),
            other => Err(format!(
                "Unknown 2D authoring tool mode '{other}' (expected inspect, bone_move, weight_brush, or ffd_drag)."
            )),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Inspect => "inspect",
            Self::BoneMove => "bone_move",
            Self::WeightBrush => "weight_brush",
            Self::FfdDrag => "ffd_drag",
        }
    }
}

/// Partial update applied by `Animation2DRoute::ConfigureAuthoringTool`.
#[derive(Clone, Debug, Default)]
pub struct SkeletonAuthoringConfigPatch2D {
    pub opened_asset_id: Option<String>,
    pub mode: Option<AuthoringToolMode2D>,
    pub node_id: Option<String>,
    pub skeleton_asset_id: Option<String>,
    pub skin_asset_id: Option<String>,
    pub clip_asset_id: Option<String>,
    pub selected_bone: Option<Option<u16>>,
    pub slot: Option<u16>,
    pub attachment: Option<String>,
    pub vertex_index: Option<u16>,
    pub brush_radius: Option<f32>,
    pub brush_strength: Option<f32>,
    pub pixels_per_unit: Option<f32>,
    pub show_mesh_wireframe: Option<bool>,
    pub timeline_index: Option<usize>,
    pub channel_index: Option<usize>,
    pub scrub_time: Option<f32>,
}

/// Bone summary returned by `InspectAuthoringState`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InspectedBone2D {
    pub index: u16,
    pub name: String,
    pub world_pos: [f32; 2],
}

/// Mesh/deformable attachment summary returned by `InspectAuthoringState`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InspectedAttachment2D {
    pub slot: u16,
    pub name: String,
    pub vertex_count: usize,
}

type BakeReceiver = Mutex<Receiver<Result<MeshBakeJobOutcome2D, MeshBakeError>>>;

/// Session-owned 2D skeletal authoring state projecting
/// [`SkeletonViewportOverlayState2D`] into `snapshot.extensions`.
pub struct SkeletonAuthoringSession2D {
    pub revision: u64,
    pub mode: AuthoringToolMode2D,
    pub node_id: String,
    pub skeleton_asset_id: String,
    pub skin_asset_id: String,
    pub clip_asset_id: String,
    pub selected_bone: Option<u16>,
    pub slot: u16,
    pub attachment: String,
    pub vertex_index: u16,
    pub brush_radius: f32,
    pub brush_strength: f32,
    pub pixels_per_unit: f32,
    pub show_mesh_wireframe: bool,
    pub timeline_index: usize,
    pub channel_index: usize,
    pub scrub_time: f32,
    skeleton: Option<Arc<Skeleton2D>>,
    skin: Option<Arc<Skin2D>>,
    clip: Option<Arc<AnimationClip2D>>,
    clip_preview: Option<SkeletalClipPreview2D>,
    clip_duration: f32,
    clip_channels: Vec<ClipChannelDescriptor2D>,
    pending_bake: Option<BakeReceiver>,
    bake_status: String,
    last_bake_error: Option<String>,
}

impl Default for SkeletonAuthoringSession2D {
    fn default() -> Self {
        Self {
            revision: 1,
            mode: AuthoringToolMode2D::Inspect,
            node_id: String::new(),
            skeleton_asset_id: String::new(),
            skin_asset_id: String::new(),
            clip_asset_id: String::new(),
            selected_bone: None,
            slot: 0,
            attachment: String::new(),
            vertex_index: 0,
            brush_radius: 24.0,
            brush_strength: 0.5,
            pixels_per_unit: 1.0,
            show_mesh_wireframe: false,
            timeline_index: 0,
            channel_index: 0,
            scrub_time: 0.0,
            skeleton: None,
            skin: None,
            clip: None,
            clip_preview: None,
            clip_duration: 1.0,
            clip_channels: Vec::new(),
            pending_bake: None,
            bake_status: String::new(),
            last_bake_error: None,
        }
    }
}

impl std::fmt::Debug for SkeletonAuthoringSession2D {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SkeletonAuthoringSession2D")
            .field("revision", &self.revision)
            .field("mode", &self.mode)
            .field("skeleton_asset_id", &self.skeleton_asset_id)
            .field("skin_asset_id", &self.skin_asset_id)
            .field("clip_asset_id", &self.clip_asset_id)
            .field("selected_bone", &self.selected_bone)
            .field("scrub_time", &self.scrub_time)
            .finish()
    }
}

fn compose_node_world_affine_2d(snapshot: &EditorPanelSnapshot, node_id: &str) -> Affine2 {
    if node_id.is_empty() {
        return Affine2::IDENTITY;
    }
    let Some(leaf) = snapshot.nodes.iter().find(|n| n.id == node_id) else {
        return Affine2::IDENTITY;
    };
    if leaf.dimension != NodeDimension::D2 {
        return Affine2::IDENTITY;
    }
    let mut chain = vec![leaf.transform_2d.clone().unwrap_or_default()];
    let mut parent = leaf.parent_id.as_deref();
    let mut visited = HashSet::from([leaf.id.as_str()]);
    while let Some(pid) = parent {
        if !visited.insert(pid) {
            break;
        }
        let Some(anc) = snapshot.nodes.iter().find(|n| n.id == pid) else {
            break;
        };
        if anc.dimension != NodeDimension::D2 {
            break;
        }
        chain.push(anc.transform_2d.clone().unwrap_or_default());
        parent = anc.parent_id.as_deref();
    }
    let mut world = Affine2::IDENTITY;
    for local in chain.iter().rev() {
        world *= Affine2::from_scale_angle_translation(
            Vec2::from_array(local.scale),
            local.rotation,
            Vec2::from_array(local.position),
        );
    }
    world
}

fn find_first_matching_skin(
    service: &ProjectImportService,
    state: &EditorState,
    skeleton_id: AssetId,
) -> Option<(String, Arc<Skin2D>)> {
    for asset in state.assets().iter().filter(|a| a.kind == SKIN_2D_TYPE) {
        if let Ok(id) = asset.id.parse::<AssetId>()
            && let Ok(skin) = read_imported_skin_2d(service, state, id)
            && acacia_animation2d::engine::skin_skeleton_id(&skin) == skeleton_id
        {
            return Some((asset.id.clone(), Arc::new(skin)));
        }
    }
    None
}

fn find_first_matching_clip(
    service: &ProjectImportService,
    state: &EditorState,
    skeleton_id: AssetId,
) -> Option<(String, Arc<AnimationClip2D>)> {
    for asset in state.assets().iter().filter(|a| a.kind == ANIMATION_CLIP_2D_TYPE) {
        if let Ok(id) = asset.id.parse::<AssetId>()
            && let Ok((clip, _)) = read_imported_clip_2d(service, state, id)
            && acacia_animation2d::engine::clip_2d_skeleton_id(&clip) == skeleton_id
        {
            return Some((asset.id.clone(), Arc::new(clip)));
        }
    }
    None
}

impl SkeletonAuthoringSession2D {
    pub fn clip_preview(&self) -> Option<&SkeletalClipPreview2D> {
        self.clip_preview.as_ref()
    }

    fn bump_revision(&mut self) {
        self.revision = self.revision.wrapping_add(1).max(1);
    }

    pub(crate) fn set_pending_bake(&mut self, rx: Receiver<Result<MeshBakeJobOutcome2D, MeshBakeError>>) {
        self.pending_bake = Some(Mutex::new(rx));
        self.bake_status = "Baking sprite mesh...".into();
        self.last_bake_error = None;
        self.bump_revision();
    }

    pub(crate) fn has_pending_bake(&self) -> bool {
        self.pending_bake.is_some()
    }

    pub(crate) fn try_take_finished_bake(&mut self) -> Option<Result<MeshBakeJobOutcome2D, MeshBakeError>> {
        let polled = {
            let rx_mutex = self.pending_bake.as_ref()?;
            rx_mutex.lock().unwrap_or_else(PoisonError::into_inner).try_recv()
        };
        match polled {
            Ok(done) => {
                self.pending_bake = None;
                self.bump_revision();
                Some(done)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.pending_bake = None;
                self.bake_status.clear();
                self.last_bake_error = Some("2D sprite mesh baker worker disconnected.".into());
                self.bump_revision();
                None
            }
        }
    }

    pub(crate) fn record_bake_completed(&mut self, status: String) {
        self.pending_bake = None;
        self.bake_status = status;
        self.last_bake_error = None;
        self.bump_revision();
    }

    pub(crate) fn record_bake_error(&mut self, error: String) {
        self.pending_bake = None;
        self.bake_status.clear();
        self.last_bake_error = Some(error);
        self.bump_revision();
    }

    fn resolve_attachments(&self) -> Vec<InspectedAttachment2D> {
        let mut out = Vec::new();
        let mut collect = |skin: &Skin2D| {
            for entry in acacia_animation2d::engine::skin_entries(skin) {
                if let Some(verts) = attachment_vertices(&entry.attachment) {
                    let count = match verts {
                        VertexVertices2D::Local(pts) => pts.len(),
                        VertexVertices2D::Weighted { influences, .. } => influences.vertex_count(),
                    };
                    if !out
                        .iter()
                        .any(|a: &InspectedAttachment2D| a.slot == entry.key.slot && a.name == entry.key.name)
                    {
                        out.push(InspectedAttachment2D {
                            slot: entry.key.slot,
                            name: entry.key.name.clone(),
                            vertex_count: count,
                        });
                    }
                }
            }
        };
        if let Some(skin) = self.skin.as_deref() {
            collect(skin);
        }
        if let Some(skel) = self.skeleton.as_deref() {
            collect(acacia_animation2d::engine::skeleton_default_skin(skel));
        }
        out
    }

    fn find_attachment_vertices(&self, slot: u16, name: &str) -> Option<&VertexVertices2D> {
        if let Some(skin) = self.skin.as_deref()
            && let Some(entry) = acacia_animation2d::engine::skin_entries(skin)
                .iter()
                .find(|e| e.key.slot == slot && e.key.name == name)
        {
            return match &entry.attachment {
                ResolvedAttachment2D::Mesh { vertices, .. } => Some(vertices),
                other => attachment_vertices(other),
            };
        }
        let skel = self.skeleton.as_deref()?;
        let entry = acacia_animation2d::engine::skin_entries(acacia_animation2d::engine::skeleton_default_skin(skel))
            .iter()
            .find(|e| e.key.slot == slot && e.key.name == name)?;
        attachment_vertices(&entry.attachment)
    }

    pub(crate) fn refresh_from_session(&mut self, session: &EditorSession) {
        self.bump_revision();
        let Ok(service) = session.project_import_service() else {
            return;
        };
        let state = session.editor_state();

        // 1. Resolve Skeleton2D first (inferring from explicit skin/clip when unset,
        //    else choosing the first project Skeleton2D).
        if self.skeleton_asset_id.is_empty()
            && let Ok(skin_id) = self.skin_asset_id.parse::<AssetId>()
            && let Ok(skin) = read_imported_skin_2d(&service, state, skin_id)
        {
            let linked = acacia_animation2d::engine::skin_skeleton_id(&skin);
            if linked != AssetId::NIL {
                self.skeleton_asset_id = linked.to_string();
            }
        }
        if self.skeleton_asset_id.is_empty()
            && let Ok(clip_id) = self.clip_asset_id.parse::<AssetId>()
            && let Ok((clip, _)) = read_imported_clip_2d(&service, state, clip_id)
        {
            let linked = acacia_animation2d::engine::clip_2d_skeleton_id(&clip);
            if linked != AssetId::NIL {
                self.skeleton_asset_id = linked.to_string();
            }
        }
        if self.skeleton_asset_id.is_empty()
            && let Some(found) = state.assets().iter().find(|a| a.kind == SKELETON_2D_TYPE)
        {
            self.skeleton_asset_id = found.id.clone();
        }

        let chosen_skel_id = self.skeleton_asset_id.parse::<AssetId>().ok();
        self.skeleton = chosen_skel_id
            .and_then(|id| read_imported_skeleton_2d(&service, state, id).ok())
            .map(Arc::new);

        // 2. Validate or pick Skin2D strictly matching `chosen_skel_id` (else leave empty).
        self.skin = None;
        if !self.skin_asset_id.is_empty() {
            if let Ok(skin_id) = self.skin_asset_id.parse::<AssetId>()
                && let Ok(skin) = read_imported_skin_2d(&service, state, skin_id)
            {
                let linked = acacia_animation2d::engine::skin_skeleton_id(&skin);
                if chosen_skel_id.is_none_or(|sid| linked == AssetId::NIL || linked == sid) {
                    self.skin = Some(Arc::new(skin));
                } else {
                    self.skin_asset_id.clear();
                }
            } else {
                self.skin_asset_id.clear();
            }
        }
        if self.skin_asset_id.is_empty()
            && let Some(sid) = chosen_skel_id
            && let Some((found_id, found_skin)) = find_first_matching_skin(&service, state, sid)
        {
            self.skin_asset_id = found_id;
            self.skin = Some(found_skin);
        }

        // 3. Validate or pick AnimationClip2D strictly matching `chosen_skel_id` (else leave empty).
        self.clip = None;
        if !self.clip_asset_id.is_empty() {
            if let Ok(clip_id) = self.clip_asset_id.parse::<AssetId>()
                && let Ok((clip, _)) = read_imported_clip_2d(&service, state, clip_id)
            {
                let linked = acacia_animation2d::engine::clip_2d_skeleton_id(&clip);
                if chosen_skel_id.is_none_or(|sid| linked == AssetId::NIL || linked == sid) {
                    self.clip = Some(Arc::new(clip));
                } else {
                    self.clip_asset_id.clear();
                }
            } else {
                self.clip_asset_id.clear();
            }
        }
        if self.clip_asset_id.is_empty()
            && let Some(sid) = chosen_skel_id
            && let Some((found_id, found_clip)) = find_first_matching_clip(&service, state, sid)
        {
            self.clip_asset_id = found_id;
            self.clip = Some(found_clip);
        }

        if let Some(skel) = self.skeleton.as_deref() {
            let bone_count = acacia_animation2d::engine::skeleton_bones(skel).len();
            if let Some(sel) = self.selected_bone
                && usize::from(sel) >= bone_count
            {
                self.selected_bone = (bone_count > 0).then_some(0);
            }
            if self.selected_bone.is_none()
                && bone_count > 0
                && matches!(
                    self.mode,
                    AuthoringToolMode2D::BoneMove | AuthoringToolMode2D::WeightBrush
                )
            {
                self.selected_bone = Some(0);
            }
        }

        let attachments = self.resolve_attachments();
        if !self.attachment.is_empty()
            && !attachments
                .iter()
                .any(|a| a.slot == self.slot && a.name == self.attachment)
        {
            self.attachment.clear();
        }
        if self.attachment.is_empty()
            && let Some(first) = attachments.first()
        {
            self.slot = first.slot;
            self.attachment = first.name.clone();
        }

        self.clip_channels.clear();
        self.clip_duration = 1.0;
        if !self.clip_asset_id.is_empty()
            && let Ok(doc) = AssetDocument::open(state, &self.clip_asset_id)
            && let Ok(text) = std::fs::read_to_string(doc.source_file())
            && let Ok((dur, channels)) = inspect_clip_2d_channels(&text)
        {
            self.clip_duration = dur;
            self.clip_channels = channels;
        }

        self.clip_preview = match (self.skeleton.clone(), self.clip.clone()) {
            (Some(skel), Some(clip)) => {
                let mut preview = SkeletalClipPreview2D::new(skel, self.skin.clone(), clip);
                preview.scrub_to(self.scrub_time);
                Some(preview)
            }
            _ => None,
        };
    }

    fn build_overlay_state(&self, snapshot: &EditorPanelSnapshot) -> SkeletonViewportOverlayState2D {
        let active_node = if !self.node_id.is_empty() {
            self.node_id.as_str()
        } else {
            snapshot.selected_node_id.as_str()
        };
        let node_affine = compose_node_world_affine_2d(snapshot, active_node);

        let mut gizmo_target = None;
        let mut stroke_mode = None;

        match self.mode {
            AuthoringToolMode2D::Inspect => {}
            AuthoringToolMode2D::BoneMove => {
                if let (Some(skel), Some(bone_idx)) = (self.skeleton.as_deref(), self.selected_bone)
                    && !self.skeleton_asset_id.is_empty()
                {
                    let pose = SkeletonPose2D::new(skel);
                    if let Some(bone_aff) = pose.bone_world_affine(bone_idx) {
                        gizmo_target = Some(SkeletonAuthoringTarget2D::BoneSetup {
                            node_id: active_node.to_owned(),
                            skeleton_asset_id: self.skeleton_asset_id.clone(),
                            bone_index: bone_idx,
                            world_pos: node_affine.transform_point2(bone_aff.translation),
                        });
                    }
                }
            }
            AuthoringToolMode2D::WeightBrush => {
                let target_skin = if !self.skin_asset_id.is_empty() {
                    &self.skin_asset_id
                } else {
                    &self.skeleton_asset_id
                };
                if let Some(bone_idx) = self.selected_bone
                    && !target_skin.is_empty()
                    && !self.attachment.is_empty()
                {
                    stroke_mode = Some(SkeletonStrokeMode2D::WeightBrush {
                        node_id: active_node.to_owned(),
                        skin_asset_id: target_skin.clone(),
                        slot: self.slot,
                        attachment: self.attachment.clone(),
                        bone_index: bone_idx,
                        radius: self.brush_radius,
                        strength: self.brush_strength,
                    });
                }
            }
            AuthoringToolMode2D::FfdDrag => {
                if !self.clip_asset_id.is_empty() && !self.attachment.is_empty() {
                    stroke_mode = Some(SkeletonStrokeMode2D::FfdDrag {
                        node_id: active_node.to_owned(),
                        clip_asset_id: self.clip_asset_id.clone(),
                        slot: self.slot,
                        attachment: self.attachment.clone(),
                        key_time: self.scrub_time,
                        vertex_index: self.vertex_index,
                        pixels_per_unit: self.pixels_per_unit,
                    });
                    if let (Some(skel), Some(verts)) = (
                        self.skeleton.as_deref(),
                        self.find_attachment_vertices(self.slot, &self.attachment),
                    ) {
                        let slot_bone = acacia_animation2d::engine::skeleton_slots(skel)
                            .get(usize::from(self.slot))
                            .map_or(0, |s| s.bone);
                        let mut cur_out = Vec::new();
                        if let Some(preview) = self.clip_preview.as_ref() {
                            let ffd = preview.deform_offsets(self.slot, &self.attachment);
                            preview.pose().deform_vertices(slot_bone, verts, ffd, &mut cur_out);
                        } else {
                            SkeletonPose2D::new(skel).deform_vertices(slot_bone, verts, None, &mut cur_out);
                        }
                        if let Some(&cur_pt) = cur_out.get(usize::from(self.vertex_index)) {
                            gizmo_target = Some(SkeletonAuthoringTarget2D::FfdVertex {
                                node_id: active_node.to_owned(),
                                clip_asset_id: self.clip_asset_id.clone(),
                                slot: self.slot,
                                attachment: self.attachment.clone(),
                                key_time: self.scrub_time,
                                vertex_index: self.vertex_index,
                                world_pos: node_affine.transform_point2(cur_pt),
                            });
                        }
                    }
                }
            }
        }

        SkeletonViewportOverlayState2D {
            node_id: self.node_id.clone(),
            selected_bone: self.selected_bone,
            show_mesh_wireframe: self.show_mesh_wireframe,
            gizmo_target,
            stroke_mode,
        }
    }

    pub(crate) fn to_inspection_json(&self) -> serde_json::Value {
        let bones: Vec<InspectedBone2D> = self
            .skeleton
            .as_deref()
            .map(|skel| {
                let pose = self
                    .clip_preview
                    .as_ref()
                    .map(SkeletalClipPreview2D::pose)
                    .cloned()
                    .unwrap_or_else(|| SkeletonPose2D::new(skel));
                acacia_animation2d::engine::skeleton_bones(skel)
                    .iter()
                    .enumerate()
                    .map(|(idx, b)| {
                        let pos = u16::try_from(idx)
                            .ok()
                            .and_then(|bi| pose.bone_world_affine(bi))
                            .map_or([0.0, 0.0], |a| a.translation.to_array());
                        InspectedBone2D {
                            index: idx as u16,
                            name: b.name.clone(),
                            world_pos: pos,
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();

        let attachments = self.resolve_attachments();
        let preview_ffd: Vec<[f32; 2]> = self
            .clip_preview
            .as_ref()
            .and_then(|p| p.deform_offsets(self.slot, &self.attachment))
            .map(|slice| slice.iter().map(|v| v.to_array()).collect())
            .unwrap_or_default();

        serde_json::json!({
            "unchanged": false,
            "open": true,
            "revision": self.revision,
            "mode": self.mode.as_str(),
            "nodeId": self.node_id,
            "skeletonAssetId": self.skeleton_asset_id,
            "skinAssetId": self.skin_asset_id,
            "clipAssetId": self.clip_asset_id,
            "selectedBone": self.selected_bone,
            "slot": self.slot,
            "attachment": self.attachment,
            "vertexIndex": self.vertex_index,
            "brushRadius": self.brush_radius,
            "brushStrength": self.brush_strength,
            "pixelsPerUnit": self.pixels_per_unit,
            "showMeshWireframe": self.show_mesh_wireframe,
            "timelineIndex": self.timeline_index,
            "channelIndex": self.channel_index,
            "scrubTime": self.scrub_time,
            "clipDuration": self.clip_duration,
            "channels": self.clip_channels,
            "bones": bones,
            "attachments": attachments,
            "previewActive": self.clip_preview.is_some(),
            "previewFfdOffsets": preview_ffd,
            "bakeInFlight": self.has_pending_bake(),
            "bakeStatus": self.bake_status,
            "bakeError": self.last_bake_error.clone().unwrap_or_default(),
        })
    }
}

impl PreviewHooks for SkeletonAuthoringSession2D {
    fn on_event(&mut self, event: PreviewEvent, session: &mut EditorSession) -> PreviewDisposition {
        match event {
            PreviewEvent::PlayEntered | PreviewEvent::PlayExited => PreviewDisposition::Keep,
            PreviewEvent::AssetReplaced => {
                self.refresh_from_session(session);
                PreviewDisposition::Keep
            }
            _ => PreviewDisposition::TearDown,
        }
    }

    fn project(&self, snapshot: &mut EditorPanelSnapshot) {
        snapshot.extensions.insert(self.build_overlay_state(snapshot));
    }

    fn watched_assets(&self) -> Vec<AssetId> {
        [
            self.skeleton_asset_id.as_str(),
            self.skin_asset_id.as_str(),
            self.clip_asset_id.as_str(),
        ]
        .into_iter()
        .filter_map(|s| s.parse::<AssetId>().ok())
        .collect()
    }
}

pub(crate) fn ensure_authoring_session(session: &mut EditorSession) {
    if session.preview::<SkeletonAuthoringSession2D>().is_none() {
        let mut tool = SkeletonAuthoringSession2D::default();
        tool.refresh_from_session(session);
        session.open_preview("animation2d-authoring", PreviewSubject::World, Box::new(tool));
    }
}

pub(crate) fn with_authoring_session_mut<R>(
    session: &mut EditorSession,
    f: impl FnOnce(&mut SkeletonAuthoringSession2D) -> R,
) -> Option<R> {
    session
        .preview_mut::<SkeletonAuthoringSession2D>()
        .map(|(_, tool)| f(tool))
}

pub(crate) fn refresh_open_authoring_session(session: &mut EditorSession) {
    let Some((_, current)) = session.preview_mut::<SkeletonAuthoringSession2D>() else {
        return;
    };
    let mut updated = SkeletonAuthoringSession2D {
        revision: current.revision,
        mode: current.mode,
        node_id: current.node_id.clone(),
        skeleton_asset_id: current.skeleton_asset_id.clone(),
        skin_asset_id: current.skin_asset_id.clone(),
        clip_asset_id: current.clip_asset_id.clone(),
        selected_bone: current.selected_bone,
        slot: current.slot,
        attachment: current.attachment.clone(),
        vertex_index: current.vertex_index,
        brush_radius: current.brush_radius,
        brush_strength: current.brush_strength,
        pixels_per_unit: current.pixels_per_unit,
        show_mesh_wireframe: current.show_mesh_wireframe,
        timeline_index: current.timeline_index,
        channel_index: current.channel_index,
        scrub_time: current.scrub_time,
        bake_status: current.bake_status.clone(),
        last_bake_error: current.last_bake_error.clone(),
        ..SkeletonAuthoringSession2D::default()
    };
    updated.refresh_from_session(session);
    if let Some((_, dst)) = session.preview_mut::<SkeletonAuthoringSession2D>() {
        let pending = dst.pending_bake.take();
        *dst = updated;
        dst.pending_bake = pending;
    }
}

struct OpenedAssetTarget2D {
    skeleton: Option<String>,
    skin: Option<String>,
    clip: Option<String>,
}

fn resolve_opened_asset_target(session: &EditorSession, opened_id: &str) -> Result<OpenedAssetTarget2D, String> {
    let state = session.editor_state();
    let kind = state
        .assets()
        .iter()
        .find(|a| a.id == opened_id)
        .map(|a| a.kind.clone())
        .or_else(|| AssetDocument::open(state, opened_id).ok().and_then(|d| d.type_header()))
        .ok_or_else(|| format!("Asset '{opened_id}' was not found in the open project."))?;
    let service = session.project_import_service().ok();
    match kind.as_str() {
        SKELETON_2D_TYPE => Ok(OpenedAssetTarget2D {
            skeleton: Some(opened_id.to_owned()),
            skin: None,
            clip: None,
        }),
        SKIN_2D_TYPE => {
            let linked_skel = service
                .as_ref()
                .zip(opened_id.parse::<AssetId>().ok())
                .and_then(|(svc, id)| read_imported_skin_2d(svc, state, id).ok())
                .map(|skin| acacia_animation2d::engine::skin_skeleton_id(&skin))
                .filter(|&sid| sid != AssetId::NIL)
                .map(|sid| sid.to_string());
            Ok(OpenedAssetTarget2D {
                skeleton: linked_skel,
                skin: Some(opened_id.to_owned()),
                clip: None,
            })
        }
        ANIMATION_CLIP_2D_TYPE => {
            let linked_skel = service
                .as_ref()
                .zip(opened_id.parse::<AssetId>().ok())
                .and_then(|(svc, id)| read_imported_clip_2d(svc, state, id).ok())
                .map(|(clip, _)| acacia_animation2d::engine::clip_2d_skeleton_id(&clip))
                .filter(|&sid| sid != AssetId::NIL)
                .map(|sid| sid.to_string());
            Ok(OpenedAssetTarget2D {
                skeleton: linked_skel,
                skin: None,
                clip: Some(opened_id.to_owned()),
            })
        }
        other => Err(format!(
            "Asset '{opened_id}' has type '{other}', which is not a 2D skeletal authoring asset."
        )),
    }
}

pub fn configure_skeleton_authoring_tool_2d(
    session: &mut EditorSession,
    patch: SkeletonAuthoringConfigPatch2D,
) -> EditorCommandResult {
    if let Some(r) = patch.brush_radius
        && (!r.is_finite() || r <= 0.0)
    {
        return EditorCommandResult::failed(
            "Brush radius must be finite and positive.",
            "animation2d",
            EditorCommandErrorKind::Validation,
            REFRESH.to_vec(),
        );
    }
    if let Some(s) = patch.brush_strength
        && (!s.is_finite() || !(-1.0..=1.0).contains(&s))
    {
        return EditorCommandResult::failed(
            "Brush strength must lie in [-1.0, 1.0].",
            "animation2d",
            EditorCommandErrorKind::Validation,
            REFRESH.to_vec(),
        );
    }
    if let Some(ppu) = patch.pixels_per_unit
        && (!ppu.is_finite() || ppu <= 0.0)
    {
        return EditorCommandResult::failed(
            "Pixels per unit must be finite and positive.",
            "animation2d",
            EditorCommandErrorKind::Validation,
            REFRESH.to_vec(),
        );
    }

    let opened_resolved = match patch.opened_asset_id.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(opened_id) => match resolve_opened_asset_target(session, opened_id.trim()) {
            Ok(target) => Some(target),
            Err(msg) => {
                return EditorCommandResult::failed(
                    msg,
                    "animation2d",
                    EditorCommandErrorKind::Validation,
                    REFRESH.to_vec(),
                );
            }
        },
        None => None,
    };

    ensure_authoring_session(session);
    with_authoring_session_mut(session, |tool| {
        if let Some(opened) = opened_resolved {
            if let Some(skel_id) = opened.skeleton {
                if tool.skeleton_asset_id != skel_id {
                    if opened.skin.is_none() {
                        tool.skin_asset_id.clear();
                    }
                    if opened.clip.is_none() {
                        tool.clip_asset_id.clear();
                    }
                }
                tool.skeleton_asset_id = skel_id;
            }
            if let Some(skin_id) = opened.skin {
                tool.skin_asset_id = skin_id;
            }
            if let Some(clip_id) = opened.clip {
                tool.clip_asset_id = clip_id;
            }
        }
        if let Some(mode) = patch.mode {
            tool.mode = mode;
        }
        if let Some(node_id) = patch.node_id {
            tool.node_id = node_id;
        }
        if let Some(skel_id) = patch.skeleton_asset_id {
            if tool.skeleton_asset_id != skel_id {
                if patch.skin_asset_id.is_none() {
                    tool.skin_asset_id.clear();
                }
                if patch.clip_asset_id.is_none() {
                    tool.clip_asset_id.clear();
                }
            }
            tool.skeleton_asset_id = skel_id;
        }
        if let Some(skin_id) = patch.skin_asset_id {
            tool.skin_asset_id = skin_id;
        }
        if let Some(clip_id) = patch.clip_asset_id {
            tool.clip_asset_id = clip_id;
        }
        if let Some(bone) = patch.selected_bone {
            tool.selected_bone = bone;
        }
        if let Some(slot) = patch.slot {
            tool.slot = slot;
        }
        if let Some(att) = patch.attachment {
            tool.attachment = att;
        }
        if let Some(vi) = patch.vertex_index {
            tool.vertex_index = vi;
        }
        if let Some(r) = patch.brush_radius {
            tool.brush_radius = r;
        }
        if let Some(s) = patch.brush_strength {
            tool.brush_strength = s;
        }
        if let Some(ppu) = patch.pixels_per_unit {
            tool.pixels_per_unit = ppu;
        }
        if let Some(wf) = patch.show_mesh_wireframe {
            tool.show_mesh_wireframe = wf;
        }
        if let Some(tl) = patch.timeline_index {
            tool.timeline_index = tl;
        }
        if let Some(ch) = patch.channel_index {
            tool.channel_index = ch;
        }
        if let Some(t) = patch.scrub_time {
            tool.scrub_time = if t.is_finite() { t.max(0.0) } else { 0.0 };
        }
    });
    refresh_open_authoring_session(session);
    EditorCommandResult::succeeded(
        "Configured 2D skeleton authoring tool.",
        "animation2d",
        REFRESH.to_vec(),
    )
}

pub fn close_skeleton_authoring_tool_2d(session: &mut EditorSession) -> EditorCommandResult {
    let Some((owner, _)) = session.preview::<SkeletonAuthoringSession2D>() else {
        return EditorCommandResult::no_op(
            "2D skeleton authoring tool is already closed.",
            "animation2d",
            REFRESH.to_vec(),
        );
    };
    session.close_preview(owner);
    EditorCommandResult::succeeded("Closed 2D skeleton authoring tool.", "animation2d", REFRESH.to_vec())
}

pub fn scrub_skeletal_clip_preview_2d(
    session: &mut EditorSession,
    clip_asset_id: Option<&str>,
    time: f32,
) -> EditorCommandResult {
    if !time.is_finite() || time < 0.0 {
        return EditorCommandResult::failed(
            "Scrub time must be finite and >= 0.",
            "animation2d",
            EditorCommandErrorKind::Validation,
            REFRESH.to_vec(),
        );
    }
    ensure_authoring_session(session);
    with_authoring_session_mut(session, |tool| {
        if let Some(id) = clip_asset_id
            && !id.is_empty()
        {
            tool.clip_asset_id = id.to_owned();
        }
        tool.scrub_time = time;
    });
    refresh_open_authoring_session(session);
    EditorCommandResult::succeeded(
        format!("Scrubbed 2D skeletal preview to {time:.3}s."),
        "animation2d",
        REFRESH.to_vec(),
    )
}

pub fn inspect_skeleton_authoring_state_2d(session: &EditorSession, since_revision: Option<u64>) -> serde_json::Value {
    match session.preview::<SkeletonAuthoringSession2D>() {
        Some((_, tool)) => {
            if since_revision == Some(tool.revision) {
                serde_json::json!({
                    "unchanged": true,
                    "open": true,
                    "revision": tool.revision,
                    "bakeInFlight": tool.has_pending_bake(),
                })
            } else {
                tool.to_inspection_json()
            }
        }
        None => serde_json::json!({
            "unchanged": since_revision == Some(0),
            "open": false,
            "revision": 0,
            "bakeInFlight": false,
        }),
    }
}
