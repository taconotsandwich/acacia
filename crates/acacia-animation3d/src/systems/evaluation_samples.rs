fn collect_active_montage_samples(
    animator: &mut Animator3D,
    asset_server: Option<&AssetServer>,
    dt: f32,
    samples: &mut HashMap<String, ActiveMontageSample>,
    finished_slots: &mut Vec<String>,
) {
    samples.clear();
    finished_slots.clear();
    let Some(server) = asset_server else {
        return;
    };

    for (slot, instance) in animator.montage_instances_mut() {
        let Some(montage) = resolve_montage_asset(server, instance.montage_id) else {
            continue;
        };
        let previous_section = instance.current_section;
        let previous_cursor = instance.cursor;
        instance.tick(dt, &montage);
        if instance.is_finished() {
            finished_slots.push(slot.clone());
            continue;
        }
        let Some(section) = montage.sections.get(instance.current_section as usize) else {
            finished_slots.push(slot.clone());
            continue;
        };
        samples.insert(
            slot.clone(),
            ActiveMontageSample {
                clip: section.clip,
                previous_cursor: if previous_section == instance.current_section {
                    previous_cursor
                } else {
                    section.clip_start
                },
                cursor: instance.cursor,
                weight: instance.blend_weight,
                root_motion: montage.root_motion,
            },
        );
    }

    for slot in finished_slots.drain(..) {
        animator.montage_instances_mut().remove(&slot);
    }
}

fn resolve_montage_asset(server: &AssetServer, montage_id: AssetId) -> Option<Arc<Montage>> {
    if montage_id == AssetId::NIL {
        return None;
    }
    if let Some(handle) = server.get_handle::<Montage>(montage_id) {
        return handle.get();
    }
    if server.has_catalog_entry(montage_id) {
        return server.load::<Montage>(montage_id).get();
    }
    None
}

fn resolve_animation_clip_asset(
    server: &AssetServer,
    clip_id: AssetId,
) -> Option<Arc<AnimationClip3D>> {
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

fn emit_sampled_clip_tag_events(
    animator: &mut Animator3D,
    entity: Entity,
    sampled_clips: &[SampledClipRange],
    asset_server: Option<&AssetServer>,
    tag_events: Option<&mut EventWriter<'_, AnimationTagEvent>>,
    sampled_assets: &mut Vec<(Arc<AnimationClip3D>, f32, f32)>,
) {
    sampled_assets.clear();
    let Some(server) = asset_server else {
        return;
    };

    for range in sampled_clips {
        let Some(clip) = resolve_animation_clip_asset(server, range.clip_id) else {
            continue;
        };
        sampled_assets.push((
            clip.clone(),
            clip.wrap_time(range.cursor),
            clip.wrap_time(range.previous_cursor),
        ));
    }

    let events = animator
        .tag_tracker_mut()
        .update_many(
            sampled_assets
                .iter()
                .map(|(clip, time, prev_time)| AnimationTagSample {
                    tags: &clip.tags,
                    time: *time,
                    prev_time: *prev_time,
                }),
        );

    if let Some(writer) = tag_events {
        for (tag_name, event_type, payload) in events {
            writer.send(AnimationTagEvent {
                entity,
                tag_name,
                event_type,
                payload,
            });
        }
    }
}

fn apply_sampled_clip_morph_tracks(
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
    morph_weights.weights.extend(
        combined
            .drain()
            .filter(|(_, weight)| weight.is_finite()),
    );
    morph_weights
        .weights
        .sort_unstable_by(|left, right| left.0.cmp(&right.0));
}
