use super::*;
use acacia_audio_bank::AudioBanksInternal as _;
use acacia_audio_midi::sampler::SamplerInternal;
use acacia_audio_source_graph::playback::SourceGraphInternal;
use acacia_audio_source_graph::runtime::GraphRendererControlInternal;
use acacia_audio_source_graph::runtime::replacement::GraphVoiceInternal;
use acacia_audio_voice::voice::granular::engine::GranulatorInternal;
use acacia_audio_voice::voice::source::VoiceSource;
use std::sync::Arc;

impl AudioState {
    pub(super) fn play_command(
        &mut self,
        source: StartSource<'_>,
        voice_id: VoiceId,
        mut start: VoiceStart,
        replacement: bool,
    ) -> Result<AudioCommand, AudioError> {
        if let StartSource::Midi(bank, timeline, options) = source {
            return Ok(AudioCommand::PlayMidi {
                voice_id,
                sampler: acacia_audio_midi::sampler::Sampler::new(
                    &self.memory(),
                    bank.clone(),
                    timeline.cloned(),
                    self.clock.sample_rate(),
                    options,
                )?,
                start,
            });
        }
        if let StartSource::Graph(graph) = source {
            let renderer = self.prepare_graph(graph)?;
            return Ok(AudioCommand::PlaySourceGraph {
                voice_id,
                graph: acacia_audio_source_graph::runtime::replacement::GraphVoice::new(renderer)?,
                start,
            });
        }
        if let StartSource::Granular(clip, options) = source {
            return Ok(AudioCommand::PlayGranular {
                voice_id,
                granular: acacia_audio_voice::voice::granular::Granulator::new(
                    clip,
                    options,
                    &self.memory(),
                )?,
                start,
            });
        }
        let StartSource::Clip(clip) = source else {
            return Ok(AudioCommand::PlayOscillator {
                voice_id,
                oscillator: source.oscillator().expect("oscillator source"),
                start,
            });
        };
        match &clip.data {
            AudioClipData::Buffer(data) => Ok(AudioCommand::PlayVoice {
                voice_id,
                source: VoiceSource::Buffer,
                clip_data: Arc::clone(data),
                clip_sample_rate: clip.sample_rate,
                clip_channels: clip.channels,
                start,
            }),
            AudioClipData::Streaming {
                path,
                codec,
                encoded,
            } => {
                use acacia_audio_codec::stream::source::StreamSource;
                use acacia_audio_voice::stream::worker::StreamOpen;
                let driver = self.stream_driver()?;
                let source = match encoded {
                    Some(bytes) => StreamSource::Bytes(Arc::clone(bytes)),
                    None => StreamSource::Path(path.clone()),
                };
                let open = StreamOpen {
                    memory: self.memory(),
                    source,
                    codec: *codec,
                    source_rate: clip.sample_rate,
                    channels: clip.channels,
                    buffers: self.stream_buffers(),
                    start_frame: start.start_frame,
                    looping: start.looping,
                    loop_region: start.loop_region.clone(),
                    total_frames: clip.frames,
                };
                let (stream, release) = if replacement {
                    driver.reopen(open)
                } else {
                    driver.open(open)
                }?;
                if start.loop_region.is_none() {
                    start.start_frame = 0;
                    start.looping = false;
                }
                Ok(AudioCommand::PlayStream {
                    voice_id,
                    stream,
                    release,
                    start,
                })
            }
        }
    }
    test_access! {
        pub(crate) fn prepare_graph(
            &mut self,
            graph: &acacia_audio_source_graph::SourceGraph,
        ) -> Result<Box<acacia_audio_source_graph::runtime::GraphRenderer>, AudioError> {
            self.banks.admit(graph.clips())?;
            let driver = graph
                .has_streams()
                .then(|| self.stream_driver())
                .transpose()?;
            let memory = self.memory();
            let context = driver
                .as_deref()
                .map(|driver| acacia_audio_voice::stream::restart::GraphStreamContext {
                    driver,
                    memory: &memory,
                    buffers: self.stream_buffers(),
                });
            let mut renderer = acacia_audio_mixer::graph_runtime::instantiate_source_graph(
                graph, context, &memory,
            )?;
            let capture: Arc<dyn acacia_audio_source_graph::GraphInputCapture> =
                self.command_capture.clone();
            renderer
                .control_mut()
                .expect("new graph controller")
                .bind_capture(capture, Arc::clone(&self.clock));
            Ok(renderer)
        }
    }

    fn stream_driver(
        &mut self,
    ) -> Result<Arc<acacia_audio_voice::stream::worker::StreamDriver>, AudioError> {
        use acacia_audio_voice::stream::worker::StreamDriver;
        if self.streams.is_none() {
            let capacity = self.runtime_config.max_stream_voices as usize;
            let limits = self.render_resources().map_or_else(
                || {
                    acacia_audio_core::RenderLimits::new(
                        self.runtime_config.buffer_size as usize,
                        2,
                    )
                },
                |resources| resources.limits,
            );
            #[cfg(not(target_arch = "wasm32"))]
            if let Some(control) = &self.runtime_control {
                self.streams = Some(control.stream_driver(
                    capacity,
                    self.diagnostics.clone(),
                    self.reclaim_rx.clone(),
                    Arc::clone(&self.clock),
                    limits,
                )?);
            }
            if self.streams.is_none() {
                self.streams = Some(StreamDriver::new(
                    capacity,
                    self.diagnostics.clone(),
                    self.reclaim_rx.clone(),
                    Arc::clone(&self.clock),
                    limits,
                    &self.memory(),
                )?);
            }
            // A runtime controller may reuse its worker across play generations.
            // Install this generation's policy before admitting its first stream.
            self.streams
                .as_ref()
                .expect("stream driver initialized")
                .configure_buffers(self.stream_buffers())?;
        }
        Ok(Arc::clone(
            self.streams.as_ref().expect("stream driver initialized"),
        ))
    }
}
