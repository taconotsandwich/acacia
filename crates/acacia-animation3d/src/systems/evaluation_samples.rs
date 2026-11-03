fn montage_asset_state(server: &AssetServer, montage_id: AssetId) -> MontageAssetState {
    if montage_id == AssetId::NIL {
        return MontageAssetState::Lost;
    }
    let handle = server.get_handle::<Montage>(montage_id).or_else(|| {
        server
            .has_catalog_entry(montage_id)
            .then(|| server.load::<Montage>(montage_id))
    });
    let Some(handle) = handle else {
        return MontageAssetState::Lost;
    };
    match handle.get() {
        Some(montage) => MontageAssetState::Ready(montage),
        None if matches!(handle.state(), HandleState::Failed | HandleState::Missing) => {
            MontageAssetState::Lost
        }
        None => MontageAssetState::Loading,
    }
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
        sampled_assets.push((clip.clone(), range.cursor, range.previous_cursor));
    }

    let events = animator
        .tag_tracker_mut()
        .update_many(
            sampled_assets
                .iter()
                .map(|(clip, cursor, previous_cursor)| AnimationTagSample {
                    tags: &clip.tags,
                    previous_cursor: *previous_cursor,
                    cursor: *cursor,
                    duration: clip.duration,
                    loop_mode: clip.loop_mode,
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
