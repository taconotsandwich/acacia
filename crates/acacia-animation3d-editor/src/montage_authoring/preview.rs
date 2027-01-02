use acacia_core::engine::EntityBits;
use std::sync::Arc;

use acacia_animation_core::ParameterLayout;
use acacia_animation3d::clip::AnimationClip3DLoader;
use acacia_animation3d::clip::streaming::ClipSegmentLoader;
use acacia_animation3d::components::{Animator3D, PoseOutput};
use acacia_animation3d::graph::node::{AnimationGraph3D, GraphNode};
use acacia_animation3d::montage::{Montage3D, Montage3DLoader, MontageInstance, MontagePlayOptions};
use acacia_animation3d::retarget::RetargetMapLoader;
use acacia_animation3d::skeleton::Skeleton3DLoader;
use acacia_animation3d::systems::evaluation::{AnimationEvalOptions, evaluate_single_entity};
use acacia_animation3d::{Skeleton3D, SkinningData};
use acacia_core::AssetId;
use acacia_core::playback::{PlaybackHandle, PlaybackStop};
use acacia_ecs::Entity;
use acacia_loader::AssetServer;

use super::{MontageAuthoringError, MontagePhase, PlaybackContribution, PlaybackResult};
use crate::retarget_authoring::{RetargetPoseFrame, RetargetPosePreview, pose_frame};

/// The preview's fixed update, so the same requests always land on the same pose.
const STEP: f32 = 1.0 / 60.0;

/// What a preview asks the playback to do at the time it is asked.
#[derive(Debug, Clone, PartialEq)]
pub enum MontagePreviewAction {
    /// Play the montage again, under its authored interruption policy.
    Interrupt,
    Stop(PlaybackStop),
    JumpTo(String),
    QueueNext {
        from: String,
        to: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct MontagePreviewRequest {
    pub time: f32,
    pub action: MontagePreviewAction,
}

/// One playback as the runtime has it at the preview's time.
#[derive(Debug, Clone, PartialEq)]
pub struct MontagePreviewPlayback {
    pub section: String,
    /// The section the runtime's links play after this one.
    pub queued: Option<String>,
    pub cursor: f32,
    pub weight: f32,
    pub phase: MontagePhase,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MontagePreviewSnapshot {
    pub time: f32,
    pub duration: f32,
    /// Changes with every replay, unlike the revision of the draft.
    pub revision: u64,
    pub active: Option<MontagePreviewPlayback>,
    pub outgoing: Vec<MontagePreviewPlayback>,
    pub result: PlaybackResult,
    pub contribution: PlaybackContribution,
    /// How many interruptions the authored policy has refused by this time.
    pub refused: usize,
    pub requests: Vec<MontagePreviewRequest>,
    pub pose: Result<RetargetPosePreview, String>,
}

/// A loader set for one preview: its assets come from the import store by id,
/// never from the running game's server.
pub(crate) fn preview_server() -> AssetServer {
    let mut server = AssetServer::new();
    server.register_loader(AnimationClip3DLoader);
    server.register_loader(ClipSegmentLoader);
    server.register_loader(Montage3DLoader);
    server.register_loader(RetargetMapLoader);
    server.register_loader(Skeleton3DLoader);
    server
}

/// Runs a compiled draft through the runtime's own evaluation on a private
/// animator, so no world, no tag event and no running playback is touched.
pub struct MontagePlayer {
    server: AssetServer,
    montage: Arc<Montage3D>,
    montage_id: AssetId,
    skeleton: Skeleton3D,
    rest: RetargetPoseFrame,
    graph: AnimationGraph3D,
    natural_duration: f32,
    animator: Animator3D,
    handle: PlaybackHandle,
    refused: usize,
    pose_output: PoseOutput,
    skinning: SkinningData,
}

impl std::fmt::Debug for MontagePlayer {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("MontagePlayer")
            .field("montage_id", &self.montage_id)
            .field("slot", &acacia_animation3d::engine::montage_slot(&self.montage))
            .finish_non_exhaustive()
    }
}

impl MontagePlayer {
    /// `server` already holds the clips, retarget maps and source skeletons the
    /// montage names.
    pub fn new(
        server: AssetServer,
        montage: Montage3D,
        skeleton_id: AssetId,
        skeleton: Skeleton3D,
    ) -> Result<Self, MontageAuthoringError> {
        let source_error = |error: String| MontageAuthoringError::MontageSource(error);
        let montage_id = AssetId::new();
        let bytes =
            acacia_animation3d::asset_codec::encode(&montage).map_err(|error| source_error(error.to_string()))?;
        server.load_from_bytes::<Montage3D>(montage_id, &bytes);
        server.process_dependencies();
        for section in acacia_animation3d::engine::montage_sections(&montage) {
            acacia_animation3d::engine::montage_section_clip(section)
                .resolve(&server, skeleton_id)
                .map_err(|error| source_error(format!("section {:?}: {error}", section.name)))?;
        }
        let graph = acacia_animation3d::engine::graph_new(
            skeleton_id,
            vec![
                GraphNode::RestPose { out: 0 },
                GraphNode::MontageSlot {
                    slot_name: acacia_animation3d::engine::montage_slot(&montage).to_owned(),
                    source: 0,
                    out: 1,
                    mask: None,
                },
                GraphNode::Output { input: 1 },
            ],
            ParameterLayout::default(),
            Vec::new(),
            2,
            0,
            Vec::new(),
        );
        let rest = pose_frame(&skeleton, acacia_animation3d::engine::skeleton_rest_pose(&skeleton))
            .map_err(|error| source_error(error.to_string()))?;
        let animator = acacia_animation3d::engine::animator_new(
            AssetId::NIL,
            0,
            acacia_animation3d::engine::graph_parameter_layout(&graph),
        );
        let pose_output = PoseOutput::new(acacia_animation3d::engine::skeleton_bone_count(&skeleton));
        Ok(Self {
            natural_duration: natural_duration(&montage),
            server,
            montage: Arc::new(montage),
            montage_id,
            skeleton,
            rest,
            graph,
            animator,
            handle: PlaybackHandle::default(),
            refused: 0,
            pose_output,
            skinning: SkinningData { matrices: Vec::new() },
        })
    }

    /// How far a preview with these requests can usefully scrub.
    pub fn duration(&self, requests: &[MontagePreviewRequest]) -> f32 {
        requests.last().map_or(0.0, |request| request.time) + self.natural_duration
    }

    /// Replay from the start, whatever was last shown: scrubbing back, or
    /// reaching a time by another path, shows the same pose.
    pub fn show(&mut self, time: f32, requests: &[MontagePreviewRequest], revision: u64) -> MontagePreviewSnapshot {
        let duration = self.duration(requests);
        let time = if time.is_finite() {
            time.clamp(0.0, duration)
        } else {
            0.0
        };
        self.animator = acacia_animation3d::engine::animator_new(
            AssetId::NIL,
            0,
            acacia_animation3d::engine::graph_parameter_layout(&self.graph),
        );
        self.handle = self.play();
        self.refused = 0;
        let mut pending = requests.iter().peekable();
        let mut now = 0.0;
        loop {
            while let Some(request) = pending.next_if(|request| request.time <= now) {
                self.apply(&request.action);
            }
            let stop = pending.peek().map_or(time, |request| request.time.min(time));
            let left = stop - now;
            let dt = left.min(STEP);
            self.evaluate(dt);
            now = if dt == left { stop } else { now + dt };
            // A request made at this very moment still has to be heard.
            if now >= time && pending.peek().is_none_or(|request| request.time > time) {
                break;
            }
        }
        let status = self.animator.query_playback(self.handle);
        let describe = |instance: &MontageInstance| self.playback(instance);
        MontagePreviewSnapshot {
            time,
            duration,
            revision,
            active: acacia_animation3d::engine::animator_montage_instances(&self.animator)
                .get(acacia_animation3d::engine::montage_slot(&self.montage))
                .map(describe),
            outgoing: acacia_animation3d::engine::animator_outgoing_montages(&self.animator)
                .iter()
                .map(|outgoing| describe(&outgoing.instance))
                .collect(),
            result: status.result,
            contribution: status.contribution,
            refused: self.refused,
            requests: requests.to_vec(),
            pose: pose_frame(&self.skeleton, &self.pose_output.local_transforms)
                .map(|pose| RetargetPosePreview::from_frames(self.rest.clone(), pose))
                .map_err(|error| error.to_string()),
        }
    }

    fn play(&mut self) -> PlaybackHandle {
        let montage = Arc::clone(&self.montage);
        acacia_animation3d::engine::animator_play_montage(
            &mut self.animator,
            &montage,
            self.montage_id,
            MontagePlayOptions::authored(&montage),
        )
    }

    fn apply(&mut self, action: &MontagePreviewAction) {
        let montage = Arc::clone(&self.montage);
        match action {
            MontagePreviewAction::Interrupt => {
                let handle = self.play();
                // A refused interruption leaves the running playback in charge.
                if self.animator.query_playback(handle).result == PlaybackResult::Rejected {
                    self.refused += 1;
                } else {
                    self.handle = handle;
                }
            }
            MontagePreviewAction::Stop(stop) => self.animator.stop_playback(self.handle, *stop),
            // A request a playback no longer answers does nothing, as in a game.
            MontagePreviewAction::JumpTo(section) => {
                let _ = acacia_animation3d::engine::animator_jump_to_montage_section(
                    &mut self.animator,
                    self.handle,
                    &montage,
                    section,
                );
            }
            MontagePreviewAction::QueueNext { from, to } => {
                let _ = acacia_animation3d::engine::animator_montage_set_next_section(
                    &mut self.animator,
                    self.handle,
                    &montage,
                    from,
                    to,
                );
            }
        }
    }

    fn evaluate(&mut self, dt: f32) {
        evaluate_single_entity(
            &self.skeleton,
            &self.graph,
            &mut self.animator,
            &mut self.pose_output,
            &mut self.skinning,
            AnimationEvalOptions {
                dt,
                asset_server: Some(&self.server),
            },
            Entity::new(0, 1),
        );
    }

    fn playback(&self, instance: &MontageInstance) -> MontagePreviewPlayback {
        let name = |index: u16| {
            acacia_animation3d::engine::montage_sections(&self.montage)
                .get(usize::from(index))
                .map_or_else(String::new, |section| section.name.clone())
        };
        MontagePreviewPlayback {
            section: name(instance.current_section),
            queued: instance
                .section_links
                .get(usize::from(instance.current_section))
                .copied()
                .flatten()
                .map(name),
            cursor: instance.cursor,
            weight: instance.blend_weight,
            phase: instance.phase,
        }
    }
}

/// From the entry along the authored links, once around if they repeat, then the
/// fade out.
fn natural_duration(montage: &Montage3D) -> f32 {
    let sections = acacia_animation3d::engine::montage_sections(montage);
    let mut visited = vec![false; sections.len()];
    let mut next = (!sections.is_empty()).then_some(0);
    let mut duration = acacia_animation3d::engine::montage_blend_out(montage).duration;
    while let Some(index) = next.filter(|index: &usize| !visited[*index]) {
        visited[index] = true;
        let section = &sections[index];
        duration += (acacia_animation3d::engine::montage_section_clip_end(section)
            - acacia_animation3d::engine::montage_section_clip_start(section))
            / acacia_animation3d::engine::montage_section_speed(section).abs();
        next = acacia_animation3d::engine::montage_section_next_section(section)
            .and_then(|name| sections.iter().position(|section| section.name == name));
    }
    duration
}
