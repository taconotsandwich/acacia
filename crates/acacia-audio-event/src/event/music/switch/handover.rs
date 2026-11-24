//! A move on its way to the sample it happens on. What comes next starts ahead of
//! that sample and waits for it, and the stops go once it is certain to sound.

use acacia_audio_clock::clock::beat_clock::BeatClockInternal;
use acacia_audio_device::event::instrument::InstrumentInternal as _;
use acacia_audio_device::event::music_switch::MusicSwitchContainerInternal as _;
use acacia_loader::Handle;

use super::SwitchTick;
use crate::event::music::boundary::music_boundary;
use crate::event::music::jump::{MusicEntry, stop_event_voices_at};
use crate::event::tick::EventTick;
use crate::{event::AudioEvents, event::EventInstance};
use acacia_audio_clock::{Quantization, ScheduledTime};
use acacia_audio_core::AudioError;
use acacia_audio_device::AudioState;
use acacia_audio_device::event::stinger::MusicSync;
use acacia_audio_mixer::event::AudioEventId;
use acacia_audio_mixer::voice::fade::Fade;

pub(super) struct Handover {
    /// Position in `rules` of the rule it follows.
    pub(super) rule: Option<usize>,
    pub(super) slot: usize,
    pub(super) case: Option<usize>,
    /// Where the playing segment leaves.
    pub(super) at: ScheduledTime,
    /// Where the destination comes in: `at`, or the exit cue of the bridge once
    /// that is known.
    pub(super) arrival: Option<ScheduledTime>,
    pub(super) bridge: Option<AudioEventId>,
    pub(super) destination: Option<AudioEventId>,
    /// The clip position the destination enters at.
    pub(super) seconds: f64,
    /// The stops are on their way, and the renderer has no way to take them back.
    /// The move lands and a later selection starts from where it lands.
    pub(super) stop_sent: bool,
    /// The bridge has taken over as the current child.
    pub(super) departed: bool,
}

impl AudioEvents {
    pub(super) fn drive_handover(
        &mut self,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
        on: &SwitchTick<'_>,
    ) -> Result<(), AudioError> {
        let Some(mut handover) = instance.music.switch.handover.take() else {
            return Ok(());
        };
        let result = self.advance_handover(instance, tick, on, &mut handover);
        if !matches!(result, Ok(true)) {
            instance.music.switch.handover = Some(handover);
        }
        result.map(drop)
    }

    /// Send the stops once what comes next is certain to sound, and hand over as
    /// each sample passes. True when the destination is the current child.
    fn advance_handover(
        &mut self,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
        on: &SwitchTick<'_>,
        handover: &mut Handover,
    ) -> Result<bool, AudioError> {
        if !handover.stop_sent {
            if !self.prepare_arrival(instance, tick, on, handover)? {
                return Ok(false);
            }
            handover.stop_sent = true;
        }
        let clock = tick.beat.clock_sample();
        let fade = on.switch.fades_of(handover.rule).0;
        let arrival = handover.arrival.clone().expect("the stops wait for it");
        let current = instance.nested.children.current;
        if handover.departed {
            self.stop_chain_at(current, tick.audio, &arrival, fade)?;
        } else {
            self.stop_chain_at(current, tick.audio, &handover.at, fade)?;
            self.stop_chain_at(handover.bridge, tick.audio, &arrival, fade)?;
            if let Some(bridge) = handover
                .bridge
                .filter(|_| clock >= handover.at.dsp_sample())
            {
                self.take_over(instance, bridge, fade)?;
                handover.departed = true;
            }
        }
        if clock < arrival.dsp_sample() {
            return Ok(false);
        }
        let destination = handover.destination.expect("the stops wait for it");
        self.take_over(instance, destination, fade)?;
        instance.nested.selection.applied = Some(handover.slot);
        instance.nested.pending = None;
        let run = &mut instance.music.switch;
        run.case = handover.case;
        run.bridge_pending = None;
        instance.error = None;
        Ok(true)
    }

    /// Get the bridge and then the destination going. True when the stops can go:
    /// the destination is certain to sound at its sample, or the bridge already
    /// sounds and it comes as soon as it can. Otherwise a late start moves the sync
    /// point, and the playing segment plays on.
    fn prepare_arrival(
        &mut self,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
        on: &SwitchTick<'_>,
        handover: &mut Handover,
    ) -> Result<bool, AudioError> {
        let late = tick.beat.clock_sample() >= handover.at.dsp_sample();
        if handover.arrival.is_none() {
            let bridge = handover.bridge.expect("without one the arrival is known");
            if !self.held_ready(bridge, tick)? {
                if late {
                    handover.at = self.next_boundary(instance, tick, on, handover)?;
                    self.instances
                        .get_mut(&bridge)
                        .expect("held segment")
                        .start_at = Some(handover.at.clone());
                }
                return Ok(false);
            }
            match self.bridge_exit(bridge, tick)? {
                Some(exit) => handover.arrival = Some(exit),
                None => return Ok(false),
            }
        }
        let destination = match handover.destination {
            Some(destination) => destination,
            None => {
                let Some(definition) = instance.nested.pending.as_ref().and_then(Handle::get)
                else {
                    return Ok(false);
                };
                let entry = MusicEntry {
                    event: on.switch.event_at(handover.slot).expect("a selected event"),
                    seconds: handover.seconds,
                    fade: on.switch.fades_of(handover.rule).1,
                    at: handover.arrival.clone().expect("known above"),
                };
                let parameters = &on.switch.child.parameters;
                let child =
                    self.start_music_child(on.id, instance, definition, entry, parameters)?;
                self.project_onto(instance, child, on.controls.0, on.controls.1);
                handover.destination = Some(child);
                child
            }
        };
        if self.held_ready(destination, tick)? {
            return Ok(true);
        }
        if !late {
            return Ok(false);
        }
        if handover.bridge.is_some() {
            return Ok(true);
        }
        handover.at = self.next_boundary(instance, tick, on, handover)?;
        handover.arrival = Some(handover.at.clone());
        self.instances
            .get_mut(&destination)
            .expect("held segment")
            .start_at = Some(handover.at.clone());
        Ok(false)
    }

    /// Whether a held segment is certain to sound at its sample, ticked out of turn
    /// so its start and the stop of what it replaces reach the renderer together.
    fn held_ready(
        &mut self,
        id: AudioEventId,
        tick: &mut EventTick<'_>,
    ) -> Result<bool, AudioError> {
        if !self.destination_ready(id) {
            self.tick_destination(id, tick)?;
        }
        let child = self.instances.get(&id).expect("held segment");
        if let Some(error) = &child.error {
            return Err(AudioError::InvalidEvent(error.clone()));
        }
        Ok(self.destination_ready(id))
    }

    /// The sync point after one that was missed, or now with nothing playing.
    fn next_boundary(
        &self,
        instance: &EventInstance,
        tick: &mut EventTick<'_>,
        on: &SwitchTick<'_>,
        handover: &Handover,
    ) -> Result<ScheduledTime, AudioError> {
        let at = match instance.nested.children.current {
            Some(_) => music_boundary(
                self.playing_segment(instance),
                on.switch.sync_of(handover.rule),
                Quantization::Immediate,
                tick.audio,
                tick.beat,
            )?,
            None => None,
        };
        Ok(at.unwrap_or_else(|| tick.beat.clock_sample().into()))
    }

    /// Where a started bridge leaves. None until its segment has loaded.
    fn bridge_exit(
        &self,
        bridge: AudioEventId,
        tick: &mut EventTick<'_>,
    ) -> Result<Option<ScheduledTime>, AudioError> {
        let held = self.instances.get(&bridge).expect("held segment");
        let segment = self.playing_segment(held);
        if !segment.definition.instrument.has_clip_timeline() {
            return Err(AudioError::InvalidEvent(format!(
                "bridge '{}': it has no clip timeline to exit from",
                held.asset_reference()
            )));
        }
        music_boundary(
            segment,
            &MusicSync::ExitCue,
            Quantization::Immediate,
            tick.audio,
            tick.beat,
        )
    }

    fn take_over(
        &mut self,
        instance: &mut EventInstance,
        child: AudioEventId,
        fade: Fade,
    ) -> Result<(), AudioError> {
        self.replace_child(instance, child, fade)?;
        self.instances
            .get_mut(&child)
            .expect("held segment")
            .music
            .held = false;
        Ok(())
    }

    /// Stop the voices of a segment and of what it plays through, at `at`.
    fn stop_chain_at(
        &mut self,
        mut next: Option<AudioEventId>,
        audio: &mut AudioState,
        at: &ScheduledTime,
        fade: Fade,
    ) -> Result<(), AudioError> {
        while let Some(member) = next.and_then(|id| self.instances.get_mut(&id)) {
            stop_event_voices_at(member, audio, at, fade)?;
            next = member.nested.children.current;
        }
        Ok(())
    }

    /// A move no stop has been sent for goes back to nothing, with the playing
    /// segment untouched.
    pub(super) fn drop_unsent(&mut self, instance: &mut EventInstance) -> Result<(), AudioError> {
        let handover = instance
            .music
            .switch
            .handover
            .take_if(|handover| !handover.stop_sent);
        let Some(handover) = handover else {
            return Ok(());
        };
        for held in [handover.bridge, handover.destination]
            .into_iter()
            .flatten()
        {
            self.retire_destination(instance, held)?;
        }
        Ok(())
    }

    /// A stopping switch takes the move with it, and an immediate stop replaces the
    /// scheduled ones.
    pub(super) fn drop_handover(&mut self, instance: &mut EventInstance) -> Result<(), AudioError> {
        let Some(handover) = instance.music.switch.handover.take() else {
            return Ok(());
        };
        if handover.stop_sent {
            self.resend_stops(instance.nested.children.current);
            self.resend_stops(handover.bridge);
        }
        let bridge = handover.bridge.filter(|_| !handover.departed);
        for held in [bridge, handover.destination].into_iter().flatten() {
            self.retire_destination(instance, held)?;
        }
        Ok(())
    }

    fn resend_stops(&mut self, mut next: Option<AudioEventId>) {
        while let Some(member) = next.and_then(|id| self.instances.get_mut(&id)) {
            for voice in &mut member.voices {
                voice.stop_sent = false;
            }
            next = member.nested.children.current;
        }
    }
}
