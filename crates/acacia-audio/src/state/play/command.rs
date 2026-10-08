use super::*;
use crate::voice::source::VoiceSource;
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
                sampler: Box::new(crate::midi::sampler::Sampler::new(
                    bank.clone(),
                    timeline.cloned(),
                    self.clock.sample_rate(),
                    options,
                )?),
                start,
            });
        }
        if let StartSource::Graph(graph) = source {
            let renderer = self.prepare_graph(graph)?;
            return Ok(AudioCommand::PlaySourceGraph {
                voice_id,
                graph: Box::new(crate::source_graph::runtime::replacement::GraphVoice::new(
                    renderer,
                )),
                start,
            });
        }
        if let StartSource::Granular(clip, options) = source {
            return Ok(AudioCommand::PlayGranular {
                voice_id,
                granular: crate::voice::granular::Granulator::new(clip, options, &self.memory())?,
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
                use crate::stream::source::StreamSource;
                use crate::stream::worker::StreamOpen;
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
    pub(crate) fn prepare_graph(
        &mut self,
        graph: &crate::SourceGraph,
    ) -> Result<Box<crate::source_graph::runtime::GraphRenderer>, AudioError> {
        self.banks.admit(graph.0.clips())?;
        let driver = graph
            .0
            .has_streams()
            .then(|| self.stream_driver())
            .transpose()?;
        let memory = self.memory();
        let context = driver
            .as_deref()
            .map(|driver| crate::stream::restart::GraphStreamContext {
                driver,
                memory: &memory,
                buffers: self.stream_buffers(),
            });
        let mut renderer = graph.0.instantiate(context, &memory)?;
        renderer
            .control
            .as_mut()
            .expect("new graph controller")
            .bind_capture(Arc::clone(&self.command_capture), Arc::clone(&self.clock));
        Ok(Box::new(renderer))
    }

    fn stream_driver(&mut self) -> Result<Arc<crate::stream::worker::StreamDriver>, AudioError> {
        use crate::stream::worker::StreamDriver;
        if self.streams.is_none() {
            let capacity = self.runtime_config.max_stream_voices as usize;
            let limits = self.render_resources().map_or_else(
                || crate::RenderLimits::new(self.runtime_config.buffer_size as usize, 2),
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
                self.streams = Some(Arc::new(StreamDriver::new(
                    capacity,
                    self.diagnostics.clone(),
                    self.reclaim_rx.clone(),
                    Arc::clone(&self.clock),
                    limits,
                )?));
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
