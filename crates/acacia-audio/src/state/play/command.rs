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
        if let StartSource::Graph(graph) = source {
            return Ok(AudioCommand::PlaySourceGraph {
                voice_id,
                graph: Box::new(graph.0.instantiate()?),
                start,
            });
        }
        if let StartSource::Granular(clip, options) = source {
            return Ok(AudioCommand::PlayGranular {
                voice_id,
                granular: Box::new(crate::voice::granular::Granulator::new(clip, options)?),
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
                use crate::stream::worker::{StreamDriver, StreamOpen};
                if self.streams.is_none() {
                    let capacity = self.runtime_config.max_stream_voices as usize;
                    #[cfg(not(target_arch = "wasm32"))]
                    if let Some(control) = &self.runtime_control {
                        self.streams = Some(control.stream_driver(
                            capacity,
                            self.diagnostics.clone(),
                            self.reclaim_rx.clone(),
                        )?);
                    }
                    if self.streams.is_none() {
                        self.streams = Some(Arc::new(StreamDriver::new(
                            capacity,
                            self.diagnostics.clone(),
                            self.reclaim_rx.clone(),
                        )?));
                    }
                }
                let source = match encoded {
                    Some(bytes) => StreamSource::Bytes(Arc::clone(bytes)),
                    None => StreamSource::Path(path.clone()),
                };
                let open = StreamOpen {
                    source,
                    codec: *codec,
                    source_rate: clip.sample_rate,
                    output_rate: self.clock.sample_rate(),
                    channels: clip.channels,
                    latency_ms: self.runtime_config.stream_ring_ms,
                    decode_frames: self.runtime_config.stream_decode_frames,
                    start_frame: start.start_frame,
                    looping: start.looping,
                    loop_region: start.loop_region.clone(),
                    total_frames: clip.frames,
                };
                let driver = self.streams.as_ref().expect("stream driver initialized");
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
}
