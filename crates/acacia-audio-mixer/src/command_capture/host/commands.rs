use super::*;

impl<H: ControlHost> Rehost for RecordedAudioCommand<SourceGraphDefinition<H>> {
    type Projected<T: ControlHost> = RecordedAudioCommand<SourceGraphDefinition<T>>;
    fn rehost<T: ControlHost>(self) -> Self::Projected<T> {
        match self {
            Self::SetVoiceSpatial { voice_id, spatial } => {
                RecordedAudioCommand::<SourceGraphDefinition<T>>::SetVoiceSpatial {
                    voice_id,
                    spatial,
                }
            }
            Self::UpdateVoice {
                source_rotation,
                voice_id,
                listeners,
                volume,
                playback_rate,
                pan,
                spatial,
            } => RecordedAudioCommand::<SourceGraphDefinition<T>>::UpdateVoice {
                source_rotation,
                voice_id,
                listeners,
                volume,
                playback_rate,
                pan,
                spatial,
            },
            Self::SetVoiceMixMatrix { voice_id, matrix } => {
                RecordedAudioCommand::<SourceGraphDefinition<T>>::SetVoiceMixMatrix {
                    voice_id,
                    matrix,
                }
            }
            Self::SetVoiceEffectParam {
                voice_id,
                slot,
                index,
                value,
            } => RecordedAudioCommand::<SourceGraphDefinition<T>>::SetVoiceEffectParam {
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
            } => RecordedAudioCommand::<SourceGraphDefinition<T>>::SetBusEffectParam {
                bus,
                slot,
                index,
                value,
            },
            Self::ClearMidiMessages { voice_id } => {
                RecordedAudioCommand::<SourceGraphDefinition<T>>::ClearMidiMessages { voice_id }
            }
            Self::SetMidiLooping { voice_id, looping } => {
                RecordedAudioCommand::<SourceGraphDefinition<T>>::SetMidiLooping {
                    voice_id,
                    looping,
                }
            }
            Self::SetAmbisonicRotation { voice_id, rotation } => {
                RecordedAudioCommand::<SourceGraphDefinition<T>>::SetAmbisonicRotation {
                    voice_id,
                    rotation,
                }
            }
            Self::SetGranular { voice_id, options } => {
                RecordedAudioCommand::<SourceGraphDefinition<T>>::SetGranular { voice_id, options }
            }
            Self::SeekGranular {
                voice_id,
                seconds,
                interpolation_seconds,
            } => RecordedAudioCommand::<SourceGraphDefinition<T>>::SeekGranular {
                voice_id,
                seconds,
                interpolation_seconds,
            },
            Self::SetOscillator {
                voice_id,
                oscillator,
            } => RecordedAudioCommand::<SourceGraphDefinition<T>>::SetOscillator {
                voice_id,
                oscillator,
            },
            Self::ResetOscillatorPhase { voice_id, phase } => {
                RecordedAudioCommand::<SourceGraphDefinition<T>>::ResetOscillatorPhase {
                    voice_id,
                    phase,
                }
            }
            Self::KeyOffVoice { voice_id } => {
                RecordedAudioCommand::<SourceGraphDefinition<T>>::KeyOffVoice { voice_id }
            }
            Self::StopVoice { voice_id, fade } => {
                RecordedAudioCommand::<SourceGraphDefinition<T>>::StopVoice { voice_id, fade }
            }
            Self::PauseVoice { voice_id } => {
                RecordedAudioCommand::<SourceGraphDefinition<T>>::PauseVoice { voice_id }
            }
            Self::ResumeVoice { voice_id } => {
                RecordedAudioCommand::<SourceGraphDefinition<T>>::ResumeVoice { voice_id }
            }
            Self::SetVoiceVolume {
                voice_id,
                volume,
                fade,
            } => RecordedAudioCommand::<SourceGraphDefinition<T>>::SetVoiceVolume {
                voice_id,
                volume,
                fade,
            },
            Self::SetVoiceDucking {
                voice_id,
                gain,
                fade,
                dsp_sample,
            } => RecordedAudioCommand::<SourceGraphDefinition<T>>::SetVoiceDucking {
                voice_id,
                gain,
                fade,
                dsp_sample,
            },
            Self::SetBusModulator {
                bus,
                slot,
                modulator,
            } => RecordedAudioCommand::<SourceGraphDefinition<T>>::SetBusModulator {
                bus,
                slot,
                modulator,
            },
            Self::ControlBusModulator { bus, slot, action } => {
                RecordedAudioCommand::<SourceGraphDefinition<T>>::ControlBusModulator {
                    bus,
                    slot,
                    action,
                }
            }
            Self::ControlVoiceModulator {
                voice_id,
                slot,
                action,
            } => RecordedAudioCommand::<SourceGraphDefinition<T>>::ControlVoiceModulator {
                voice_id,
                slot,
                action,
            },
            Self::SetBusSidechain { bus, sidechain } => {
                RecordedAudioCommand::<SourceGraphDefinition<T>>::SetBusSidechain { bus, sidechain }
            }
            Self::SetVoiceTapeSpeed {
                voice_id,
                speed,
                ramp,
            } => RecordedAudioCommand::<SourceGraphDefinition<T>>::SetVoiceTapeSpeed {
                voice_id,
                speed,
                ramp,
            },
            Self::SetVoicePlaybackRate {
                voice_id,
                playback_rate,
            } => RecordedAudioCommand::<SourceGraphDefinition<T>>::SetVoicePlaybackRate {
                voice_id,
                playback_rate,
            },
            Self::SetVoicePan { voice_id, pan } => {
                RecordedAudioCommand::<SourceGraphDefinition<T>>::SetVoicePan { voice_id, pan }
            }
            Self::SetVoicePosition {
                source_rotation,
                voice_id,
                position,
            } => RecordedAudioCommand::<SourceGraphDefinition<T>>::SetVoicePosition {
                source_rotation,
                voice_id,
                position,
            },
            Self::SetVoiceCone { voice_id, cone } => {
                RecordedAudioCommand::<SourceGraphDefinition<T>>::SetVoiceCone { voice_id, cone }
            }
            Self::SetVoiceOcclusion {
                voice_id,
                occlusion,
            } => RecordedAudioCommand::<SourceGraphDefinition<T>>::SetVoiceOcclusion {
                voice_id,
                occlusion,
            },
            Self::SetVoiceListenerOcclusion {
                voice_id,
                listener,
                occlusion,
            } => RecordedAudioCommand::<SourceGraphDefinition<T>>::SetVoiceListenerOcclusion {
                voice_id,
                listener,
                occlusion,
            },
            Self::SetVoiceListenerOcclusions {
                voice_id,
                occlusion,
            } => RecordedAudioCommand::<SourceGraphDefinition<T>>::SetVoiceListenerOcclusions {
                voice_id,
                occlusion,
            },
            Self::SetBusVolume { bus, volume, fade } => {
                RecordedAudioCommand::<SourceGraphDefinition<T>>::SetBusVolume { bus, volume, fade }
            }
            Self::SetVoiceSend { voice_id, send } => {
                RecordedAudioCommand::<SourceGraphDefinition<T>>::SetVoiceSend { voice_id, send }
            }
            Self::SetVoiceReverbLevel { voice_id, level } => {
                RecordedAudioCommand::<SourceGraphDefinition<T>>::SetVoiceReverbLevel {
                    voice_id,
                    level,
                }
            }
            Self::SetEffectSidechain { target, slot, key } => {
                RecordedAudioCommand::<SourceGraphDefinition<T>>::SetEffectSidechain {
                    target,
                    slot,
                    key,
                }
            }
            Self::MoveEffect {
                target,
                slot,
                position,
            } => RecordedAudioCommand::<SourceGraphDefinition<T>>::MoveEffect {
                target,
                slot,
                position,
            },
            Self::SetVoiceEffectBypass {
                voice_id,
                slot,
                bypass,
            } => RecordedAudioCommand::<SourceGraphDefinition<T>>::SetVoiceEffectBypass {
                voice_id,
                slot,
                bypass,
            },
            Self::SetBusEffectBypass { bus, slot, bypass } => {
                RecordedAudioCommand::<SourceGraphDefinition<T>>::SetBusEffectBypass {
                    bus,
                    slot,
                    bypass,
                }
            }
            Self::SetBusSend {
                source,
                target,
                level,
                tap,
            } => RecordedAudioCommand::<SourceGraphDefinition<T>>::SetBusSend {
                source,
                target,
                level,
                tap,
            },
            Self::SetVcaVolume { vca, volume, fade } => {
                RecordedAudioCommand::<SourceGraphDefinition<T>>::SetVcaVolume { vca, volume, fade }
            }
            Self::SetBusMute { bus_id, muted } => {
                RecordedAudioCommand::<SourceGraphDefinition<T>>::SetBusMute { bus_id, muted }
            }
            Self::SetBusSolo { bus_id, soloed } => {
                RecordedAudioCommand::<SourceGraphDefinition<T>>::SetBusSolo { bus_id, soloed }
            }
            Self::SetBusPause { bus_id, paused } => {
                RecordedAudioCommand::<SourceGraphDefinition<T>>::SetBusPause { bus_id, paused }
            }
            Self::SetListener { index, listener } => {
                RecordedAudioCommand::<SourceGraphDefinition<T>>::SetListener { index, listener }
            }
            Self::SetVoiceListeners {
                voice_id,
                selection,
            } => RecordedAudioCommand::<SourceGraphDefinition<T>>::SetVoiceListeners {
                voice_id,
                selection,
            },
            Self::SetMasterVolume { volume } => {
                RecordedAudioCommand::<SourceGraphDefinition<T>>::SetMasterVolume { volume }
            }
            Self::SetSpeedOfSound { speed } => {
                RecordedAudioCommand::<SourceGraphDefinition<T>>::SetSpeedOfSound { speed }
            }
            Self::SetDspClockPause { paused } => {
                RecordedAudioCommand::<SourceGraphDefinition<T>>::SetDspClockPause { paused }
            }
            Self::SeekVoice { voice_id, frame } => {
                RecordedAudioCommand::<SourceGraphDefinition<T>>::SeekVoice { voice_id, frame }
            }
            Self::SetVoiceLoop {
                voice_id,
                looping,
                loop_region,
            } => RecordedAudioCommand::<SourceGraphDefinition<T>>::SetVoiceLoop {
                voice_id,
                looping,
                loop_region,
            },
            Self::Playback { playback } => {
                RecordedAudioCommand::<SourceGraphDefinition<T>>::Playback {
                    playback: playback.rehost::<T>(),
                }
            }
            Self::Prepared { command } => {
                RecordedAudioCommand::<SourceGraphDefinition<T>>::Prepared { command }
            }
            Self::Timed { command } => {
                RecordedAudioCommand::<SourceGraphDefinition<T>>::Timed { command }
            }
            Self::Group { group } => RecordedAudioCommand::<SourceGraphDefinition<T>>::Group {
                group: group.rehost::<T>(),
            },
            Self::GraphReplacement { replacement } => {
                RecordedAudioCommand::<SourceGraphDefinition<T>>::GraphReplacement {
                    replacement: replacement.rehost::<T>(),
                }
            }
            Self::Transition { transition } => {
                RecordedAudioCommand::<SourceGraphDefinition<T>>::Transition {
                    transition: transition.rehost::<T>(),
                }
            }
            Self::Mixer { command } => {
                RecordedAudioCommand::<SourceGraphDefinition<T>>::Mixer { command }
            }
            Self::StreamReplacement { replacement } => {
                RecordedAudioCommand::<SourceGraphDefinition<T>>::StreamReplacement { replacement }
            }
            Self::Analyzer { command } => {
                RecordedAudioCommand::<SourceGraphDefinition<T>>::Analyzer { command }
            }
            Self::Mix { command } => {
                RecordedAudioCommand::<SourceGraphDefinition<T>>::Mix { command }
            }
            Self::Spatial { command } => {
                RecordedAudioCommand::<SourceGraphDefinition<T>>::Spatial { command }
            }
            Self::Reflect { command } => {
                RecordedAudioCommand::<SourceGraphDefinition<T>>::Reflect { command }
            }
            Self::Output { command } => {
                RecordedAudioCommand::<SourceGraphDefinition<T>>::Output { command }
            }
            Self::Unavailable { command } => {
                RecordedAudioCommand::<SourceGraphDefinition<T>>::Unavailable { command }
            }
        }
    }
}
