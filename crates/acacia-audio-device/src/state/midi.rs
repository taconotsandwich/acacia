use super::{AudioState, oscillator::StartSource};
use acacia_audio_clock::ScheduledTime;
use acacia_audio_clock::clock::deadline::ScheduledTimeInternal;
use acacia_audio_core::{AudioError, VoiceId};
use acacia_audio_mixer::sampler::SamplerInternal;
use acacia_audio_mixer::sampler::queue::PacketInternal;
use acacia_audio_mixer::{
    command::AudioCommand, midi::bank::MidiSampleBank, midi::file::MidiFileTimeline,
    midi::message::MidiMessage, midi::sampler::MidiSamplerMonitor,
    midi::sampler::MidiSamplerOptions, state::options::PlayOptions,
};

pub(crate) struct TrackedMidi {
    pub options: MidiSamplerOptions,
    pub monitor: MidiSamplerMonitor,
    pub bank: MidiSampleBank,
    pub timeline: Option<MidiFileTimeline>,
}

impl AudioState {
    /// Render a sample bank through an ordinary voice. With no file timeline,
    /// the sampler remains alive until stopped or keyed off. Voice playback
    /// rate bends sample pitch; MIDI-file timing follows rendered output frames.
    /// End of file clears queued live input and releases all remaining notes.
    pub fn play_midi(
        &mut self,
        bank: &MidiSampleBank,
        timeline: Option<&MidiFileTimeline>,
        sampler: MidiSamplerOptions,
        options: &PlayOptions,
    ) -> Result<VoiceId, AudioError> {
        self.play_source(StartSource::Midi(bank, timeline, sampler), options)
    }

    pub fn midi_sampler(&self, voice: VoiceId) -> Result<MidiSamplerOptions, AudioError> {
        Ok(self.tracked_midi(voice)?.options)
    }

    pub fn midi_sampler_monitor(&self, voice: VoiceId) -> Result<MidiSamplerMonitor, AudioError> {
        Ok(self.tracked_midi(voice)?.monitor.clone())
    }

    /// Queue a complete MIDI message on the DSP clock. File events precede
    /// live messages at the same sample. Voice/bus pause holds dispatch; overdue
    /// messages are applied in deadline/admission order when rendering resumes.
    /// Callback queue rejection is reported by MidiSamplerMonitor.
    pub fn send_midi(
        &self,
        voice_id: VoiceId,
        message: MidiMessage,
        at: impl Into<ScheduledTime>,
    ) -> Result<(), AudioError> {
        self.send_midi_with(voice_id, message.as_bytes().len(), at.into(), || {
            Ok(message)
        })
    }
    test_access! {

        #[cfg(feature = "ffi")]
        pub(crate) fn send_midi_bytes(
            &self,
            voice_id: VoiceId,
            bytes: &[u8],
            at: ScheduledTime,
        ) -> Result<(), AudioError> {
            acacia_audio_mixer::midi::message::validate(bytes)?;
            self.send_midi_with(voice_id, bytes.len(), at, || MidiMessage::new(bytes))
        }
    }

    fn send_midi_with(
        &self,
        voice_id: VoiceId,
        bytes: usize,
        at: ScheduledTime,
        build: impl FnOnce() -> Result<MidiMessage, AudioError>,
    ) -> Result<(), AudioError> {
        let source = self.tracked_midi(voice_id)?;
        if bytes > source.options.max_message_bytes as usize
            || bytes > source.options.queue.max_bytes as usize
        {
            return Err(invalid(
                "message exceeds the sampler's decoder or queue byte budget",
            ));
        }
        at.validate(self)?;
        self.send_control(AudioCommand::SendMidi {
            voice_id,
            packet: acacia_audio_mixer::midi::sampler::queue::Packet::prepare(
                bytes,
                at,
                &self.memory(),
                build,
            )?,
        })
    }

    pub fn clear_midi_messages(&self, voice_id: VoiceId) -> Result<(), AudioError> {
        self.tracked_midi(voice_id)?;
        self.send_control(AudioCommand::ClearMidiMessages { voice_id })
    }

    /// Reconstruct the file's controllers, held notes, sample positions and
    /// envelopes on the calling thread, then use the normal voice seek ramp.
    /// Chasing uses the current voice playback rate; live input is cleared.
    pub fn seek_midi(&self, voice_id: VoiceId, frame: u64) -> Result<(), AudioError> {
        let source = self.tracked_midi(voice_id)?;
        let timeline = source
            .timeline
            .as_ref()
            .ok_or_else(|| invalid("live sampler has no file timeline"))?;
        if frame > timeline.duration_frames() {
            return Err(invalid("seek exceeds the file duration"));
        }
        let mut sampler = acacia_audio_mixer::midi::sampler::Sampler::new(
            &self.memory(),
            source.bank.clone(),
            Some(timeline.clone()),
            self.clock.sample_rate(),
            source.options,
        )?;
        sampler.seek_file(frame, self.voice_playback_rate(voice_id).unwrap_or(1.0))?;
        sampler.bind_monitor(source.monitor.clone());
        self.send_control(AudioCommand::ReplaceMidi { voice_id, sampler })
    }

    pub fn set_midi_looping(&mut self, voice_id: VoiceId, looping: bool) -> Result<(), AudioError> {
        if self.tracked_midi(voice_id)?.timeline.is_none() {
            return Err(invalid("live sampler has no file timeline"));
        }
        if looping
            && self
                .tracked_midi(voice_id)?
                .timeline
                .as_ref()
                .is_some_and(|value| value.duration_frames() == 0)
        {
            return Err(invalid(
                "looping requires a MIDI file with positive duration",
            ));
        }
        self.send_control(AudioCommand::SetMidiLooping { voice_id, looping })?;
        self.tracked_voices
            .get_mut(&voice_id)
            .expect("tracked voice")
            .midi
            .as_mut()
            .expect("MIDI sampler")
            .options
            .looping = looping;
        Ok(())
    }

    fn tracked_midi(&self, voice: VoiceId) -> Result<&TrackedMidi, AudioError> {
        self.tracked(voice)?
            .midi
            .as_ref()
            .ok_or_else(|| invalid("voice is not a MIDI sampler"))
    }
}
test_access! {

fn invalid(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter {
        name: "MIDI sampler",
        reason,
    }
}
}
