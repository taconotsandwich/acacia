use super::*;

impl<H: ControlHost> Rehost for RecordedAudioCommand<AudioSourceGraphDefinition<H>> {
    type Projected<T: ControlHost> = RecordedAudioCommand<AudioSourceGraphDefinition<T>>;
    fn rehost<T: ControlHost>(self) -> Self::Projected<T> {
        match self {
            Self::SetVoiceSpatial { voice_id, spatial } => {
                RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::SetVoiceSpatial { voice_id, spatial }
            }
            Self::UpdateVoice {
                source_rotation,
                voice_id,
                listeners,
                volume,
                playback_rate,
                pan,
                spatial,
            } => RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::UpdateVoice {
                source_rotation,
                voice_id,
                listeners,
                volume,
                playback_rate,
                pan,
                spatial,
            },
            Self::SetVoiceMixMatrix { voice_id, matrix } => {
                RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::SetVoiceMixMatrix { voice_id, matrix }
            }
            Self::SetVoiceEffectParam {
                voice_id,
                slot,
                index,
                value,
            } => RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::SetVoiceEffectParam {
                voice_id,
                slot,
                index,
                value,
            },
            Self::SetBusEffectParam {
                bus,
                slot,
                index,
                value,
            } => RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::SetBusEffectParam {
                bus,
                slot,
                index,
                value,
            },
            Self::ClearMidiMessages { voice_id } => {
                RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::ClearMidiMessages { voice_id }
            }
            Self::SetMidiLooping { voice_id, looping } => {
                RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::SetMidiLooping { voice_id, looping }
            }
            Self::SetAmbisonicRotation { voice_id, rotation } => {
                RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::SetAmbisonicRotation { voice_id, rotation }
            }
            Self::SetGranular { voice_id, options } => {
                RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::SetGranular { voice_id, options }
            }
            Self::SeekGranular {
                voice_id,
                seconds,
                interpolation_seconds,
            } => RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::SeekGranular {
                voice_id,
                seconds,
                interpolation_seconds,
            },
            Self::SetOscillator { voice_id, oscillator } => {
                RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::SetOscillator { voice_id, oscillator }
            }
            Self::ResetOscillatorPhase { voice_id, phase } => {
                RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::ResetOscillatorPhase { voice_id, phase }
            }
            Self::KeyOffVoice { voice_id } => {
                RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::KeyOffVoice { voice_id }
            }
            Self::StopVoice { voice_id, fade } => {
                RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::StopVoice { voice_id, fade }
            }
            Self::PauseVoice { voice_id } => {
                RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::PauseVoice { voice_id }
            }
            Self::ResumeVoice { voice_id } => {
                RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::ResumeVoice { voice_id }
            }
            Self::SetVoiceVolume { voice_id, volume, fade } => {
                RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::SetVoiceVolume { voice_id, volume, fade }
            }
            Self::SetVoiceDucking {
                voice_id,
                gain,
                fade,
                dsp_sample,
            } => RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::SetVoiceDucking {
                voice_id,
                gain,
                fade,
                dsp_sample,
            },
            Self::SetBusModulator { bus, slot, modulator } => {
                RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::SetBusModulator { bus, slot, modulator }
            }
            Self::ControlBusModulator { bus, slot, action } => {
                RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::ControlBusModulator { bus, slot, action }
            }
            Self::ControlVoiceModulator { voice_id, slot, action } => {
                RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::ControlVoiceModulator { voice_id, slot, action }
            }
            Self::SetBusSidechain { bus, sidechain } => {
                RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::SetBusSidechain { bus, sidechain }
            }
            Self::SetVoiceTapeSpeed { voice_id, speed, ramp } => {
                RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::SetVoiceTapeSpeed { voice_id, speed, ramp }
            }
            Self::SetVoicePlaybackRate {
                voice_id,
                playback_rate,
            } => RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::SetVoicePlaybackRate {
                voice_id,
                playback_rate,
            },
            Self::SetVoicePan { voice_id, pan } => {
                RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::SetVoicePan { voice_id, pan }
            }
            Self::SetVoicePosition {
                source_rotation,
                voice_id,
                position,
            } => RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::SetVoicePosition {
                source_rotation,
                voice_id,
                position,
            },
            Self::SetVoiceCone { voice_id, cone } => {
                RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::SetVoiceCone { voice_id, cone }
            }
            Self::SetVoiceOcclusion { voice_id, occlusion } => {
                RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::SetVoiceOcclusion { voice_id, occlusion }
            }
            Self::SetVoiceListenerOcclusion {
                voice_id,
                listener,
                occlusion,
            } => RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::SetVoiceListenerOcclusion {
                voice_id,
                listener,
                occlusion,
            },
            Self::SetVoiceListenerOcclusions { voice_id, occlusion } => {
                RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::SetVoiceListenerOcclusions {
                    voice_id,
                    occlusion,
                }
            }
            Self::SetBusVolume { bus, volume, fade } => {
                RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::SetBusVolume { bus, volume, fade }
            }
            Self::SetVoiceSend { voice_id, send } => {
                RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::SetVoiceSend { voice_id, send }
            }
            Self::SetVoiceReverbLevel { voice_id, level } => {
                RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::SetVoiceReverbLevel { voice_id, level }
            }
            Self::SetEffectSidechain { target, slot, key } => {
                RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::SetEffectSidechain { target, slot, key }
            }
            Self::MoveEffect { target, slot, position } => {
                RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::MoveEffect { target, slot, position }
            }
            Self::SetVoiceEffectBypass { voice_id, slot, bypass } => {
                RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::SetVoiceEffectBypass { voice_id, slot, bypass }
            }
            Self::SetBusEffectBypass { bus, slot, bypass } => {
                RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::SetBusEffectBypass { bus, slot, bypass }
            }
            Self::SetBusSend {
                source,
                target,
                level,
                tap,
            } => RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::SetBusSend {
                source,
                target,
                level,
                tap,
            },
            Self::SetVcaVolume { vca, volume, fade } => {
                RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::SetVcaVolume { vca, volume, fade }
            }
            Self::SetBusMute { bus_id, muted } => {
                RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::SetBusMute { bus_id, muted }
            }
            Self::SetBusSolo { bus_id, soloed } => {
                RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::SetBusSolo { bus_id, soloed }
            }
            Self::SetBusPause { bus_id, paused } => {
                RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::SetBusPause { bus_id, paused }
            }
            Self::SetListener { index, listener } => {
                RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::SetListener { index, listener }
            }
            Self::SetListenerZoneFilter { index, filter } => {
                RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::SetListenerZoneFilter { index, filter }
            }
            Self::SetVoiceListeners { voice_id, selection } => {
                RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::SetVoiceListeners { voice_id, selection }
            }
            Self::SetMasterVolume { volume } => {
                RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::SetMasterVolume { volume }
            }
            Self::SetSpeedOfSound { speed } => {
                RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::SetSpeedOfSound { speed }
            }
            Self::SetDspClockPause { paused } => {
                RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::SetDspClockPause { paused }
            }
            Self::SeekVoice { voice_id, frame } => {
                RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::SeekVoice { voice_id, frame }
            }
            Self::SetVoiceLoop {
                voice_id,
                looping,
                loop_region,
            } => RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::SetVoiceLoop {
                voice_id,
                looping,
                loop_region,
            },
            Self::Playback { playback } => RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::Playback {
                playback: playback.rehost::<T>(),
            },
            Self::Prepared { command } => RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::Prepared { command },
            Self::Timed { command } => RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::Timed { command },
            Self::Group { group } => RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::Group {
                group: group.rehost::<T>(),
            },
            Self::GraphReplacement { replacement } => {
                RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::GraphReplacement {
                    replacement: replacement.rehost::<T>(),
                }
            }
            Self::Transition { transition } => RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::Transition {
                transition: transition.rehost::<T>(),
            },
            Self::Mixer { command } => RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::Mixer { command },
            Self::StreamReplacement { replacement } => {
                RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::StreamReplacement { replacement }
            }
            Self::Analyzer { command } => RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::Analyzer { command },
            Self::Mix { command } => RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::Mix { command },
            Self::Spatial { command } => RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::Spatial { command },
            Self::Reflect { command } => RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::Reflect { command },
            Self::Output { command } => RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::Output { command },
            Self::Unavailable { command } => {
                RecordedAudioCommand::<AudioSourceGraphDefinition<T>>::Unavailable { command }
            }
        }
    }
}
