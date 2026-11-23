use super::*;

fn frame(seconds: f64, rate: f64) -> u64 {
    (seconds * rate).round() as u64
}

impl AudioEvents {
    pub(in crate::event) fn advance_layered_timeline(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
        mut frames: u64,
        endpoint: u64,
        rate: f64,
        emit_notices: bool,
    ) {
        if frames == 0 {
            return;
        }
        let region = instance
            .definition
            .timeline
            .loop_region
            .as_ref()
            .filter(|_| !instance.key_off)
            .map(|region| {
                (
                    frame(f64::from(region.start), rate),
                    frame(f64::from(region.end), rate),
                )
            })
            .filter(|(start, end)| end > start);
        let mut cursor = frame(instance.timeline, rate);
        let mut sample = endpoint.saturating_sub(frames);
        if let Some((start, end)) = region
            && cursor >= end
        {
            cursor = start + (cursor - start) % (end - start);
        }
        while frames > 0 {
            if let Some((start, end)) = region.filter(|(start, _)| cursor == *start) {
                let skipped = self.skip_old_layered_cycles(
                    instance,
                    frames / (end - start),
                    start,
                    end,
                    rate,
                    emit_notices,
                );
                let skipped_frames = skipped * (end - start);
                frames -= skipped_frames;
                sample = sample.saturating_add(skipped_frames);
                if frames == 0 {
                    break;
                }
            }
            let count = region.map_or(frames, |(_, end)| frames.min(end - cursor));
            if emit_notices {
                self.emit_layered_range(id, instance, cursor, count, sample, rate);
            }
            cursor = cursor.saturating_add(count);
            sample = sample.saturating_add(count);
            frames -= count;
            if let Some((start, end)) = region
                && cursor == end
            {
                cursor = start;
            }
        }
        instance.timeline = cursor as f64 / rate;
        instance.initial_markers_sent = true;
    }

    fn skip_old_layered_cycles(
        &mut self,
        instance: &mut EventInstance,
        cycles: u64,
        start: u64,
        end: u64,
        rate: f64,
        emit_notices: bool,
    ) -> u64 {
        if !emit_notices {
            return cycles;
        }
        let timeline = &instance.definition.timeline;
        let entries = timeline.markers.len() + timeline.actions.len();
        // Bound scanning work as well as queue size after a delayed game update.
        let keep = acacia_audio_mixer::clock::scheduling::MAX_PENDING_NOTICES
            .checked_div(entries)
            .unwrap_or(0) as u64;
        let skipped = cycles.saturating_sub(keep);
        if skipped == 0 {
            return 0;
        }
        let in_loop = |seconds: f32| (start..end).contains(&frame(f64::from(seconds), rate));
        let markers = timeline
            .markers
            .iter()
            .filter(|marker| in_loop(marker.position_seconds))
            .count() as u64;
        self.notices
            .record_dropped(skipped.saturating_mul(markers).saturating_mul(2));
        if timeline
            .actions
            .iter()
            .any(|action| in_loop(action.position_seconds))
        {
            instance.timeline_actions.lost_markers();
        }
        skipped
    }

    fn emit_layered_range(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
        start: u64,
        frames: u64,
        sample: u64,
        rate: f64,
    ) {
        for (index, marker) in instance.definition.timeline.markers.iter().enumerate() {
            let position = frame(f64::from(marker.position_seconds), rate);
            // The cursor names the next frame; the interval is half-open so a
            // boundary marker cannot precede its first rendered sample.
            if position >= start && position - start < frames {
                self.notices.push(AudioNotice::Marker {
                    event: id,
                    marker: index as u32,
                    dsp_sample: sample.saturating_add(position - start),
                });
            }
        }
        for (index, action) in instance.definition.timeline.actions.iter().enumerate() {
            let position = frame(f64::from(action.position_seconds), rate);
            if position >= start && position - start < frames {
                instance
                    .timeline_actions
                    .push(index, sample.saturating_add(position - start));
            }
        }
    }
}
