use super::*;
use acacia_audio_spatial::RecordedAudioReverbZones;

impl<H: ControlHost> Rehost for AudioCommandCaptureLog<super::super::MixerCaptureDocument<H>> {
    type Projected<T: ControlHost> = AudioCommandCaptureLog<super::super::MixerCaptureDocument<T>>;
    fn rehost<T: ControlHost>(self) -> Self::Projected<T> {
        let Self {
            checkpoint,
            analyzer_observations,
            stream_observations,
            sample_rate,
            start_dsp_sample,
            runtime_generation,
            config,
            status,
            commands,
            graph_inputs,
            render_blocks,
        } = self;
        AudioCommandCaptureLog::<super::super::MixerCaptureDocument<T>> {
            checkpoint: checkpoint.rehost::<T>(),
            analyzer_observations,
            stream_observations,
            sample_rate,
            start_dsp_sample,
            runtime_generation,
            config,
            status,
            commands: commands.rehost::<T>(),
            graph_inputs,
            render_blocks,
        }
    }
}

impl<H: ControlHost> Rehost for AudioCommandRecord<super::super::MixerCaptureDocument<H>> {
    type Projected<T: ControlHost> = AudioCommandRecord<super::super::MixerCaptureDocument<T>>;
    fn rehost<T: ControlHost>(self) -> Self::Projected<T> {
        let Self {
            sequence,
            submitted_dsp_sample,
            command,
            disposition,
            application,
        } = self;
        AudioCommandRecord::<super::super::MixerCaptureDocument<T>> {
            sequence,
            submitted_dsp_sample,
            command: command.rehost::<T>(),
            disposition,
            application,
        }
    }
}

impl<H: ControlHost> Rehost for RecordedGraph<AudioSourceGraphDefinition<H>> {
    type Projected<T: ControlHost> = RecordedGraph<AudioSourceGraphDefinition<T>>;
    fn rehost<T: ControlHost>(self) -> Self::Projected<T> {
        let Self {
            id,
            definition,
            options,
            sample_rate,
            clips,
            clip_nodes,
            history,
        } = self;
        RecordedGraph::<AudioSourceGraphDefinition<T>> {
            id,
            definition: definition.rehost::<T>(),
            options,
            sample_rate,
            clips,
            clip_nodes,
            history,
        }
    }
}

impl<H: ControlHost> Rehost
    for RecordedGraphReplacement<
        RecordedGraph<
            AudioSourceGraphDefinition<H>,
            BTreeMap<String, RecordedGraphClip>,
            Vec<(u32, RecordedGraphClipSource)>,
            Vec<u8>,
        >,
    >
{
    type Projected<T: ControlHost> = RecordedGraphReplacement<
        RecordedGraph<
            AudioSourceGraphDefinition<T>,
            BTreeMap<String, RecordedGraphClip>,
            Vec<(u32, RecordedGraphClipSource)>,
            Vec<u8>,
        >,
    >;
    fn rehost<T: ControlHost>(self) -> Self::Projected<T> {
        let Self {
            voice_id,
            graph,
            at,
            fade,
        } = self;
        RecordedGraphReplacement::<
            RecordedGraph<
                AudioSourceGraphDefinition<T>,
                BTreeMap<String, RecordedGraphClip>,
                Vec<(u32, RecordedGraphClipSource)>,
                Vec<u8>,
            >,
        > {
            voice_id,
            graph: graph.rehost::<T>(),
            at,
            fade,
        }
    }
}

impl<H: ControlHost> Rehost
    for RecordedGraphReplacementState<
        Box<
            RecordedGraph<
                AudioSourceGraphDefinition<H>,
                BTreeMap<String, RecordedGraphClip>,
                Vec<(u32, RecordedGraphClipSource)>,
                Vec<u8>,
            >,
        >,
    >
{
    type Projected<T: ControlHost> = RecordedGraphReplacementState<
        Box<
            RecordedGraph<
                AudioSourceGraphDefinition<T>,
                BTreeMap<String, RecordedGraphClip>,
                Vec<(u32, RecordedGraphClipSource)>,
                Vec<u8>,
            >,
        >,
    >;
    fn rehost<T: ControlHost>(self) -> Self::Projected<T> {
        let Self {
            graph,
            at,
            requested_fade,
            fade,
            started,
            complete,
        } = self;
        RecordedGraphReplacementState::<
            Box<
                RecordedGraph<
                    AudioSourceGraphDefinition<T>,
                    BTreeMap<String, RecordedGraphClip>,
                    Vec<(u32, RecordedGraphClipSource)>,
                    Vec<u8>,
                >,
            >,
        > {
            graph: graph.rehost::<T>(),
            at,
            requested_fade,
            fade,
            started,
            complete,
        }
    }
}

impl<H: ControlHost> Rehost
    for RecordedMixerState<
        RecordedBusGraph,
        Vec<
            Option<
                RecordedMixerVoice<
                    RecordedPreparedVoice<
                        RecordedPlayback<AudioSourceGraphDefinition<H>>,
                        Vec<AudioAutomationPoint>,
                        Vec<u32>,
                        super::RecordedAnalyzer,
                        Vec<u8>,
                        Box<acacia_audio_midi::sampler::recording::RecordedMidiSampler>,
                    >,
                >,
            >,
        >,
        Vec<Option<RecordedSpatialVoice>>,
        RecordedAudioReverbZones,
        AudioSpeakerLayout,
        Vec<u8>,
        Vec<crate::RecordedGroupCheckpoint>,
        Vec<
            Option<
                crate::RecordedTransition<Vec<RecordedPreparedVoice<RecordedPlayback<AudioSourceGraphDefinition<H>>>>>,
            >,
        >,
    >
{
    type Projected<T: ControlHost> = RecordedMixerState<
        RecordedBusGraph,
        Vec<
            Option<
                RecordedMixerVoice<
                    RecordedPreparedVoice<
                        RecordedPlayback<AudioSourceGraphDefinition<T>>,
                        Vec<AudioAutomationPoint>,
                        Vec<u32>,
                        super::RecordedAnalyzer,
                        Vec<u8>,
                        Box<acacia_audio_midi::sampler::recording::RecordedMidiSampler>,
                    >,
                >,
            >,
        >,
        Vec<Option<RecordedSpatialVoice>>,
        RecordedAudioReverbZones,
        AudioSpeakerLayout,
        Vec<u8>,
        Vec<crate::RecordedGroupCheckpoint>,
        Vec<
            Option<
                crate::RecordedTransition<Vec<RecordedPreparedVoice<RecordedPlayback<AudioSourceGraphDefinition<T>>>>>,
            >,
        >,
    >;
    fn rehost<T: ControlHost>(self) -> Self::Projected<T> {
        let Self {
            position,
            graph,
            active,
            scheduled,
            spatial,
            reverb,
            compensation,
            groups,
            transitions,
            reflections,
            limits,
            layout,
            sample_rate,
            spatializer,
            master_id,
            master_volume,
            listeners,
            speed_of_sound,
            default_speed_of_sound,
            paused,
        } = self;
        RecordedMixerState::<
            RecordedBusGraph,
            Vec<
                Option<
                    RecordedMixerVoice<
                        RecordedPreparedVoice<
                            RecordedPlayback<AudioSourceGraphDefinition<T>>,
                            Vec<AudioAutomationPoint>,
                            Vec<u32>,
                            super::RecordedAnalyzer,
                            Vec<u8>,
                            Box<acacia_audio_midi::sampler::recording::RecordedMidiSampler>,
                        >,
                    >,
                >,
            >,
            Vec<Option<RecordedSpatialVoice>>,
            RecordedAudioReverbZones,
            AudioSpeakerLayout,
            Vec<u8>,
            Vec<crate::RecordedGroupCheckpoint>,
            Vec<
                Option<
                    crate::RecordedTransition<
                        Vec<RecordedPreparedVoice<RecordedPlayback<AudioSourceGraphDefinition<T>>>>,
                    >,
                >,
            >,
        > {
            position,
            graph,
            active: active.rehost::<T>(),
            scheduled: scheduled.rehost::<T>(),
            spatial,
            reverb,
            compensation,
            groups,
            transitions: transitions.rehost::<T>(),
            reflections,
            limits,
            layout,
            sample_rate,
            spatializer,
            master_id,
            master_volume,
            listeners,
            speed_of_sound,
            default_speed_of_sound,
            paused,
        }
    }
}

impl<H: ControlHost> Rehost
    for RecordedMixerVoice<
        RecordedPreparedVoice<
            RecordedPlayback<AudioSourceGraphDefinition<H>>,
            Vec<AudioAutomationPoint>,
            Vec<u32>,
            super::RecordedAnalyzer,
            Vec<u8>,
            Box<acacia_audio_midi::sampler::recording::RecordedMidiSampler>,
        >,
    >
{
    type Projected<T: ControlHost> = RecordedMixerVoice<
        RecordedPreparedVoice<
            RecordedPlayback<AudioSourceGraphDefinition<T>>,
            Vec<AudioAutomationPoint>,
            Vec<u32>,
            super::RecordedAnalyzer,
            Vec<u8>,
            Box<acacia_audio_midi::sampler::recording::RecordedMidiSampler>,
        >,
    >;
    fn rehost<T: ControlHost>(self) -> Self::Projected<T> {
        let Self {
            voice,
            physical_slot,
            group_start,
        } = self;
        RecordedMixerVoice::<
            RecordedPreparedVoice<
                RecordedPlayback<AudioSourceGraphDefinition<T>>,
                Vec<AudioAutomationPoint>,
                Vec<u32>,
                super::RecordedAnalyzer,
                Vec<u8>,
                Box<acacia_audio_midi::sampler::recording::RecordedMidiSampler>,
            >,
        > {
            voice: voice.rehost::<T>(),
            physical_slot,
            group_start,
        }
    }
}

impl<H: ControlHost> Rehost for RecordedPlayback<AudioSourceGraphDefinition<H>> {
    type Projected<T: ControlHost> = RecordedPlayback<AudioSourceGraphDefinition<T>>;
    fn rehost<T: ControlHost>(self) -> Self::Projected<T> {
        let Self {
            voice_id,
            source,
            start,
        } = self;
        RecordedPlayback::<AudioSourceGraphDefinition<T>> {
            voice_id,
            source: source.rehost::<T>(),
            start,
        }
    }
}

impl<H: ControlHost> Rehost for RecordedPreparedVoice<RecordedPlayback<AudioSourceGraphDefinition<H>>> {
    type Projected<T: ControlHost> = RecordedPreparedVoice<RecordedPlayback<AudioSourceGraphDefinition<T>>>;
    fn rehost<T: ControlHost>(self) -> Self::Projected<T> {
        let Self {
            playback,
            source_snapshot,
            release_snapshot,
            stream_routes,
            state,
            virtual_away,
            transport,
            reverb,
            listener_occlusion,
            paths,
            fade,
            ducking,
            ducking_sample,
            volume_fade,
            tape,
            seek_ramp,
            gain_automation,
            pan_automation,
            transpose_automation,
            send_automation,
            analyzers,
            resample_phase_bits,
            resample_history_bits,
            modulators,
        } = self;
        RecordedPreparedVoice::<RecordedPlayback<AudioSourceGraphDefinition<T>>> {
            playback: playback.rehost::<T>(),
            source_snapshot,
            release_snapshot,
            stream_routes,
            state,
            virtual_away,
            transport,
            reverb,
            listener_occlusion,
            paths,
            fade,
            ducking,
            ducking_sample,
            volume_fade,
            tape,
            seek_ramp,
            gain_automation,
            pan_automation,
            transpose_automation,
            send_automation,
            analyzers,
            resample_phase_bits,
            resample_history_bits,
            modulators,
        }
    }
}

impl<H: ControlHost> Rehost for RecordedSource<AudioSourceGraphDefinition<H>> {
    type Projected<T: ControlHost> = RecordedSource<AudioSourceGraphDefinition<T>>;
    fn rehost<T: ControlHost>(self) -> Self::Projected<T> {
        match self {
            Self::Midi { sampler } => RecordedSource::<AudioSourceGraphDefinition<T>>::Midi { sampler },
            Self::Stream { stream, release } => {
                RecordedSource::<AudioSourceGraphDefinition<T>>::Stream { stream, release }
            }
            Self::Graph { graph, replacement } => RecordedSource::<AudioSourceGraphDefinition<T>>::Graph {
                graph: graph.rehost::<T>(),
                replacement: replacement.rehost::<T>(),
            },
            Self::Buffer {
                source,
                samples,
                sample_rate,
                channels,
            } => RecordedSource::<AudioSourceGraphDefinition<T>>::Buffer {
                source,
                samples,
                sample_rate,
                channels,
            },
            Self::Oscillator { options } => RecordedSource::<AudioSourceGraphDefinition<T>>::Oscillator { options },
            Self::Granular {
                samples,
                sample_rate,
                channels,
                options,
            } => RecordedSource::<AudioSourceGraphDefinition<T>>::Granular {
                samples,
                sample_rate,
                channels,
                options,
            },
        }
    }
}

impl<H: ControlHost> Rehost
    for RecordedTransition<Vec<RecordedPreparedVoice<RecordedPlayback<AudioSourceGraphDefinition<H>>>>>
{
    type Projected<T: ControlHost> =
        RecordedTransition<Vec<RecordedPreparedVoice<RecordedPlayback<AudioSourceGraphDefinition<T>>>>>;
    fn rehost<T: ControlHost>(self) -> Self::Projected<T> {
        let Self {
            voices,
            old,
            at,
            fade,
            late_policy,
            overlap,
            bridge,
            sample_rate,
            readiness,
            cancellation,
            fade_commit,
            checkpoint,
        } = self;
        RecordedTransition::<Vec<RecordedPreparedVoice<RecordedPlayback<AudioSourceGraphDefinition<T>>>>> {
            voices: voices.rehost::<T>(),
            old,
            at,
            fade,
            late_policy,
            overlap,
            bridge,
            sample_rate,
            readiness,
            cancellation,
            fade_commit,
            checkpoint,
        }
    }
}

impl<H: ControlHost> Rehost for RecordedVoiceGroup<Vec<RecordedPlayback<AudioSourceGraphDefinition<H>>>> {
    type Projected<T: ControlHost> = RecordedVoiceGroup<Vec<RecordedPlayback<AudioSourceGraphDefinition<T>>>>;
    fn rehost<T: ControlHost>(self) -> Self::Projected<T> {
        let Self { voices, gate } = self;
        RecordedVoiceGroup::<Vec<RecordedPlayback<AudioSourceGraphDefinition<T>>>> {
            voices: voices.rehost::<T>(),
            gate,
        }
    }
}
