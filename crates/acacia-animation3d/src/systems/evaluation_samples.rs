use std::collections::HashMap;
use std::sync::Arc;

use acacia_core::{AssetId, AssetState, Entity};
use acacia_ecs::system::param::EventWriter;
use acacia_loader::AssetServer;

use crate::clip::{AnimationClip3D, LoopMode};
use crate::components::{Animator3D, MontageAssetState};
use crate::graph::eval::{ActiveMontageSample, SampledClipRange};
use crate::montage::Montage3D;
use crate::morph::MorphWeights;
use crate::tags::{AnimationTagEvent, AnimationTagSample};

pub(super) fn montage_asset_state(server: &AssetServer, montage_id: AssetId) -> MontageAssetState {
    if montage_id == AssetId::NIL {
        return MontageAssetState::Lost;
    }
    let handle = server.get_handle::<Montage3D>(montage_id).or_else(|| {
        server
            .has_catalog_entry(montage_id)
            .then(|| server.load::<Montage3D>(montage_id))
    });
    let Some(handle) = handle else {
        return MontageAssetState::Lost;
    };
    match handle.get() {
        Some(montage) => MontageAssetState::Ready(montage),
        None if matches!(handle.state(), AssetState::Failed | AssetState::Missing) => MontageAssetState::Lost,
        None => MontageAssetState::Loading,
    }
}

fn resolve_animation_clip_asset(server: &AssetServer, clip_id: AssetId) -> Option<Arc<AnimationClip3D>> {
    if clip_id == AssetId::NIL {
        return None;
    }
    if let Some(handle) = server.get_handle::<AnimationClip3D>(clip_id) {
        return handle.get();
    }
    if server.has_catalog_entry(clip_id) {
        return server.load::<AnimationClip3D>(clip_id).get();
    }
    None
}

/// One stretch of a montage section this update covered, for its events.
pub(super) struct SampledSection {
    montage: Arc<Montage3D>,
    section: u16,
    previous_cursor: f32,
    cursor: f32,
    lands: bool,
}

impl SampledSection {
    fn tag_sample(&self) -> Option<AnimationTagSample<'_>> {
        let section = self.montage.sections.get(self.section as usize)?;
        Some(AnimationTagSample {
            tags: &section.tags,
            previous_cursor: self.previous_cursor - section.clip_start,
            cursor: self.cursor - section.clip_start,
            duration: section.clip_end - section.clip_start,
            loop_mode: LoopMode::Once,
            lands: self.lands,
        })
    }
}

/// What each montage covered this update, in slot order so events replay exactly.
fn collect_sampled_sections(
    montages: &HashMap<String, Vec<ActiveMontageSample>>,
    server: &AssetServer,
    sampled: &mut Vec<SampledSection>,
) {
    sampled.clear();
    let mut slots: Vec<_> = montages.iter().filter(|(_, samples)| !samples.is_empty()).collect();
    slots.sort_unstable_by_key(|(slot, _)| *slot);
    for sample in slots.into_iter().flat_map(|(_, samples)| samples) {
        let MontageAssetState::Ready(montage) = montage_asset_state(server, sample.montage_id) else {
            continue;
        };
        if let Some(left) = sample.left_section {
            sampled.push(SampledSection {
                montage: Arc::clone(&montage),
                section: left.section,
                previous_cursor: left.from,
                cursor: left.to,
                lands: false,
            });
        }
        sampled.push(SampledSection {
            montage,
            section: sample.section,
            previous_cursor: sample.previous_cursor,
            cursor: sample.cursor,
            lands: true,
        });
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn emit_sampled_clip_tag_events(
    animator: &mut Animator3D,
    entity: Entity,
    sampled_clips: &[SampledClipRange],
    montages: &HashMap<String, Vec<ActiveMontageSample>>,
    asset_server: Option<&AssetServer>,
    mut tag_events: Option<&mut EventWriter<'_, AnimationTagEvent>>,
    mut engine_events: Option<&mut acacia_events::EngineEventQueue>,
    sampled_assets: &mut Vec<(Arc<AnimationClip3D>, f32, f32)>,
    sampled_sections: &mut Vec<SampledSection>,
) {
    sampled_assets.clear();
    let Some(server) = asset_server else {
        return;
    };
    collect_sampled_sections(montages, server, sampled_sections);

    for range in sampled_clips {
        let Some(clip) = resolve_animation_clip_asset(server, range.clip_id) else {
            continue;
        };
        sampled_assets.push((clip.clone(), range.cursor, range.previous_cursor));
    }

    let events = animator.tag_tracker_mut().update_many(
        sampled_assets
            .iter()
            .map(|(clip, cursor, previous_cursor)| AnimationTagSample {
                tags: &clip.tags,
                previous_cursor: *previous_cursor,
                cursor: *cursor,
                duration: clip.duration,
                loop_mode: clip.loop_mode,
                lands: true,
            })
            .chain(sampled_sections.iter().filter_map(SampledSection::tag_sample)),
    );

    if tag_events.is_none() && engine_events.is_none() {
        return;
    }
    for (tag_name, event_type, payload) in events {
        if let Some(queue) = engine_events.as_deref_mut() {
            let phase = match event_type {
                crate::tags::TagEventType::Enter => acacia_events::EventPhase::Start,
                crate::tags::TagEventType::Exit => acacia_events::EventPhase::End,
            };
            let mut draft = acacia_events::EventDraft::new(acacia_events::EventId::ANIMATION_TAG, phase);
            draft.source_entity = entity;
            draft.value_shape = Some(acacia_events::ValueShape::List);
            queue.push_with_arena(draft, |writer| encode_tag_payload(writer, &tag_name, &payload));
        }
        if let Some(writer) = tag_events.as_deref_mut() {
            writer.send(AnimationTagEvent {
                entity,
                tag_name,
                event_type,
                payload,
            });
        }
    }
}

fn encode_tag_payload(
    writer: &mut acacia_events::ArenaWriter<'_>,
    tag_name: &str,
    payload: &crate::tags::TagPayload,
) -> bool {
    if !writer.write_str(tag_name) {
        return false;
    }
    match payload {
        crate::tags::TagPayload::None => writer.write_u32(0),
        crate::tags::TagPayload::Map(map) => {
            let mut entries: Vec<_> = map.iter().collect();
            entries.sort_by(|a, b| a.0.cmp(b.0));
            let Ok(count) = u32::try_from(entries.len()) else {
                return false;
            };
            if !writer.write_u32(count) {
                return false;
            }
            for (key, value) in entries {
                if !writer.write_str(key) {
                    return false;
                }
                let ok = match value {
                    acacia_value::Value::Float(v) => writer.write_u8(0) && writer.write_f32(*v as f32),
                    acacia_value::Value::Int(v) => {
                        i32::try_from(*v).is_ok_and(|n| writer.write_u8(1) && writer.write_i32(n))
                    }
                    acacia_value::Value::Bool(v) => writer.write_u8(2) && writer.write_u8(u8::from(*v)),
                    acacia_value::Value::String(s) => writer.write_u8(3) && writer.write_str(s),
                    acacia_value::Value::Vec3(v) => {
                        writer.write_u8(4) && writer.write_f32(v.x) && writer.write_f32(v.y) && writer.write_f32(v.z)
                    }
                    acacia_value::Value::Asset(id) => writer.write_u8(5) && writer.write_bytes(id.value().as_bytes()),
                    _ => false,
                };
                if !ok {
                    return false;
                }
            }
            true
        }
    }
}

pub(super) fn apply_sampled_clip_morph_tracks(
    morph_weights: Option<&mut MorphWeights>,
    sampled_clips: &[SampledClipRange],
    asset_server: Option<&AssetServer>,
    combined: &mut HashMap<String, f32>,
    streams: &mut crate::clip_source::ClipStreamCache,
) {
    combined.clear();
    let Some(morph_weights) = morph_weights else {
        return;
    };
    let Some(server) = asset_server else {
        morph_weights.weights.clear();
        return;
    };

    for range in sampled_clips {
        let Some(clip) = resolve_animation_clip_asset(server, range.clip_id) else {
            continue;
        };
        let tracks = match clip.resolve_tracks(Some(server), range.cursor, streams) {
            Ok(tracks) => tracks,
            // A pose segment is still loading: keep last frame's weights.
            Err(crate::ClipSampleError::Unavailable { .. }) => {
                combined.clear();
                return;
            }
            Err(_) => continue,
        };
        let time = clip.wrap_time(range.cursor);
        for track in &tracks.tracks().morphs {
            let weight = track.weights.sample(time) * range.weight;
            if weight.is_finite() {
                *combined.entry(track.target_name.clone()).or_default() += weight;
            }
        }
    }

    morph_weights.weights.clear();
    morph_weights
        .weights
        .extend(combined.drain().filter(|(_, weight)| weight.is_finite()));
    morph_weights
        .weights
        .sort_unstable_by(|left, right| left.0.cmp(&right.0));
}
