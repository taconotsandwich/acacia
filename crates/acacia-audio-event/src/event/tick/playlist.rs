//! One tick of a playlist. Its segments run as children of the event. The next
//! one starts ahead of time and waits for the exit cue of the one playing, so
//! the two meet on a sample whatever blocks render them.

use acacia_audio_clock::clock::beat_clock::BeatClockInternal;
use acacia_audio_device::event::instrument::InstrumentInternal as _;
use std::sync::Arc;

use acacia_loader::HandleState;

use super::EventTick;
use crate::event::music::{
    HeldSegment, MusicEntry, PlaylistRun, entry_seconds, music_boundary, stop_event_voices_at,
};
use crate::event::nested::ChildRequest;
use crate::event::reference::refuse_cycle;
use crate::{event::AudioEvents, event::EventInstance, event::EventState};
use acacia_audio_clock::Quantization;
use acacia_audio_core::AudioError;
use acacia_audio_device::ConcurrencyPlayback;
use acacia_audio_device::{
    AudioEventDefinition, event::playlist::MusicPlaylist, event::stinger::MusicSync,
};
use acacia_audio_mixer::event::AudioEventId;
use acacia_audio_mixer::voice::fade::Fade;

/// How far ahead of its boundary a segment starts. Short enough that a pause
/// rarely meets a stop already sent, long enough for a stream to get ready.
const LOOKAHEAD_SECONDS: u64 = 1;

/// One tick's inputs for starting a segment.
struct NextSegment<'a> {
    playlist: &'a MusicPlaylist,
    event: &'a str,
    definition: Arc<AudioEventDefinition>,
    seconds: f64,
    controls: (f32, f32),
}

fn playlist_run(instance: &mut EventInstance) -> &mut PlaylistRun {
    instance
        .music
        .playlist
        .as_mut()
        .expect("a ticking playlist has its run")
}

impl AudioEvents {
    pub(super) fn update_playlist(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
        playlist: &MusicPlaylist,
    ) -> Result<(), AudioError> {
        if matches!(instance.state, EventState::Created | EventState::Stopped) {
            return Ok(());
        }
        if instance.state == EventState::Stopping {
            self.drop_held_segment(instance)?;
            return self.stop_children(id, instance);
        }
        if instance.music.playlist.is_none() {
            instance.music.playlist = Some(PlaylistRun::new(&playlist.root, &self.memory)?);
        }
        let controls = self.apply_automation(instance, tick.mixer)?;
        if instance.key_off || instance.error.is_some() {
            self.stop_planning(instance)?;
        }
        let stop_sent = playlist_run(instance)
            .held
            .as_ref()
            .is_some_and(|held| held.stop_sent);
        if (!instance.paused() || stop_sent)
            && let Err(error) = self.advance_playlist(id, instance, tick, playlist, controls)
        {
            if instance.nested.children.current.is_none()
                || matches!(
                    error,
                    AudioError::CommandQueueFull | AudioError::NoVoiceSlot
                )
            {
                return Err(error);
            }
            // The playing segment finishes and the event ends with this.
            instance.error = Some(error.to_string());
        }
        let current = instance.nested.children.current;
        let held = playlist_run(instance).held.as_ref().map(|held| held.child);
        if let (Some(seconds), Some(child)) = (instance.seek, current) {
            self.set_timeline_position(child, seconds)?;
            instance.seek = None;
        }
        for child in [current, held].into_iter().flatten() {
            self.project_onto(instance, child, controls.0, controls.1);
        }
        if current.is_none() && playlist_run(instance).exhausted() {
            if instance.nested.children.retiring.is_empty() {
                self.finish_parent(id, instance);
            } else {
                instance.state = EventState::Stopping;
            }
        }
        Ok(())
    }

    /// Hand over to a held segment whose time has come, then get the next one
    /// going. The next definition starts loading as soon as a segment plays.
    fn advance_playlist(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
        playlist: &MusicPlaylist,
        controls: (f32, f32),
    ) -> Result<(), AudioError> {
        self.drive_held_segment(instance, tick)?;
        let run = playlist_run(instance);
        if run.held.is_some() {
            return Ok(());
        }
        if !run.planned {
            run.planned = run.cursor.advance(&playlist.root, &mut self.random);
            if !run.planned {
                return Ok(());
            }
        }
        let event = run
            .cursor
            .segment(&playlist.root)
            .expect("the cursor stops on a segment");
        let Some(definition) = segment_definition(instance, tick, event)? else {
            return Ok(());
        };
        let seconds = entry_seconds(&definition, None, 0.0)
            .map_err(|error| AudioError::InvalidEvent(format!("segment '{event}': {error}")))?;
        let next = NextSegment {
            playlist,
            event,
            definition,
            seconds,
            controls,
        };
        match instance.nested.children.current {
            Some(current) => self.start_segment_ahead(id, instance, tick, current, next),
            None => self.start_segment_now(id, instance, tick, next),
        }
    }

    /// Nothing is playing: the first segment, or one after a segment that had no
    /// exit to meet. The first follows the event's own start.
    fn start_segment_now(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
        next: NextSegment<'_>,
    ) -> Result<(), AudioError> {
        if playlist_run(instance).started {
            instance.start_at = None;
        }
        let request = ChildRequest {
            event: next.event,
            parameters: &next.playlist.child.parameters,
            fade: Fade::NONE,
            at: None,
        };
        if !self.reselect_child(id, instance, tick, request)? {
            return Ok(());
        }
        let child = instance.nested.children.current.expect("started segment");
        if next.seconds > 0.0 {
            let child = self.instances.get_mut(&child).expect("started segment");
            child.seek = Some(next.seconds);
            child.timeline = next.seconds;
        }
        let run = playlist_run(instance);
        run.planned = false;
        run.started = true;
        Ok(())
    }

    /// Start the planned segment once the exit of the playing one is close. A
    /// segment with no exit to compute plays out, and the next follows it.
    fn start_segment_ahead(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
        current: AudioEventId,
        next: NextSegment<'_>,
    ) -> Result<(), AudioError> {
        let playing = self
            .instances
            .get(&current)
            .expect("parent retains its child");
        if !playing.definition.instrument.has_clip_timeline()
            || playing.state != EventState::Playing
            || playing.spawned == 0
            || playing.music.shell
            || playing.transition.is_some()
        {
            return Ok(());
        }
        let Some(at) = music_boundary(
            playing,
            &MusicSync::ExitCue,
            Quantization::Immediate,
            tick.audio,
            tick.beat,
        )?
        else {
            return Ok(());
        };
        let lookahead = u64::from(tick.beat.sample_rate()) * LOOKAHEAD_SECONDS;
        if at.dsp_sample().saturating_sub(tick.beat.clock_sample()) > lookahead {
            return Ok(());
        }
        refuse_cycle(instance, &next.definition)?;
        // Room for the segment this replaces and for the held one if it fails.
        let growth = instance
            .nested
            .children
            .retiring
            .prepare_growth(2, &self.memory)?;
        instance.nested.children.retiring.commit_growth(growth);
        // The next segment replaces this one, so the two do not compete, and a
        // looped segment fits under its own instance limit.
        self.concurrency
            .lock()
            .members
            .remove(&ConcurrencyPlayback::Event(current));
        let entry = MusicEntry {
            event: next.event,
            seconds: next.seconds,
            fade: Fade::NONE,
            at: at.clone(),
        };
        let child = self.start_music_child(
            id,
            instance,
            next.definition,
            entry,
            &next.playlist.child.parameters,
        )?;
        instance.nested.pending = None;
        let run = playlist_run(instance);
        run.planned = false;
        run.held = Some(HeldSegment {
            child,
            at,
            stop_sent: false,
        });
        self.project_onto(instance, child, next.controls.0, next.controls.1);
        self.drive_held_segment(instance, tick)
    }

    /// Stop the playing segment at the boundary once the held one is certain to
    /// start there, and hand over when the boundary has passed. A held segment
    /// that is late moves the boundary instead of leaving a gap.
    fn drive_held_segment(
        &mut self,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
    ) -> Result<(), AudioError> {
        let Some(mut held) = playlist_run(instance).held.clone() else {
            return Ok(());
        };
        let clock = tick.beat.clock_sample();
        if !held.stop_sent {
            if !self.destination_ready(held.child) {
                self.tick_destination(held.child, tick)?;
            }
            let child = self.instances.get(&held.child).expect("held segment");
            if let Some(error) = &child.error {
                return Err(AudioError::InvalidEvent(error.clone()));
            }
            if !self.destination_ready(held.child) {
                if clock >= held.at.dsp_sample() {
                    self.move_held_boundary(instance, tick, &mut held)?;
                    playlist_run(instance).held = Some(held);
                }
                return Ok(());
            }
            held.stop_sent = true;
            playlist_run(instance).held = Some(held.clone());
        }
        let playing = instance.nested.children.current;
        if let Some(playing) = playing.and_then(|id| self.instances.get_mut(&id)) {
            stop_event_voices_at(playing, tick.audio, &held.at, Fade::NONE)?;
        }
        if clock >= held.at.dsp_sample() {
            self.replace_child(instance, held.child, Fade::NONE)?;
            self.instances
                .get_mut(&held.child)
                .expect("held segment")
                .music
                .held = false;
            let run = playlist_run(instance);
            run.held = None;
            run.started = true;
        }
        Ok(())
    }

    /// The held segment missed its boundary. It meets the playing segment's next
    /// exit, or starts as soon as it can when there is none.
    fn move_held_boundary(
        &mut self,
        instance: &EventInstance,
        tick: &mut EventTick<'_>,
        held: &mut HeldSegment,
    ) -> Result<(), AudioError> {
        let playing = instance
            .nested
            .children
            .current
            .and_then(|id| self.instances.get(&id));
        let at = match playing {
            Some(playing) => music_boundary(
                playing,
                &MusicSync::ExitCue,
                Quantization::Immediate,
                tick.audio,
                tick.beat,
            )?,
            None => None,
        };
        held.at = at
            .clone()
            .unwrap_or_else(|| tick.beat.clock_sample().into());
        self.instances
            .get_mut(&held.child)
            .expect("held segment")
            .start_at = at;
        Ok(())
    }

    /// Nothing further starts. A held segment goes too, unless the stop of the
    /// playing one is already on its way.
    fn stop_planning(&mut self, instance: &mut EventInstance) -> Result<(), AudioError> {
        let run = playlist_run(instance);
        run.cursor.finish();
        run.planned = false;
        let held = run.held.take_if(|held| !held.stop_sent);
        instance.nested.pending = None;
        match held {
            Some(held) => self.retire_destination(instance, held.child),
            None => Ok(()),
        }
    }

    /// A stopping playlist takes its held segment with it, and an immediate stop
    /// replaces the scheduled one.
    fn drop_held_segment(&mut self, instance: &mut EventInstance) -> Result<(), AudioError> {
        let Some(held) = instance
            .music
            .playlist
            .as_mut()
            .and_then(|run| run.held.take())
        else {
            return Ok(());
        };
        if held.stop_sent {
            let playing = instance.nested.children.current;
            if let Some(playing) = playing.and_then(|id| self.instances.get_mut(&id)) {
                for voice in &mut playing.voices {
                    voice.stop_sent = false;
                }
            }
        }
        self.retire_destination(instance, held.child)
    }
}

/// The planned segment's definition, once it has loaded. The handle lives in
/// `nested.pending` until the segment starts.
fn segment_definition(
    instance: &mut EventInstance,
    tick: &mut EventTick<'_>,
    event: &str,
) -> Result<Option<Arc<AudioEventDefinition>>, AudioError> {
    let unavailable =
        |reason: String| AudioError::InvalidEvent(format!("segment '{event}': {reason}"));
    if instance.nested.pending.is_none() {
        instance.nested.pending =
            Some((tick.resolve_event)(event).map_err(|error| unavailable(error.to_string()))?);
    }
    let handle = instance.nested.pending.as_ref().expect("resolved segment");
    if matches!(handle.state(), HandleState::Failed | HandleState::Missing) {
        return Err(unavailable(handle.error().map_or_else(
            || "the event asset is missing".into(),
            |error| error.to_string(),
        )));
    }
    Ok(handle.get())
}
