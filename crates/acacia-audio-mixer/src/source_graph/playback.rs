use super::definition::{SourceGraphDefinition, SourceGraphNodeKind};
use crate::ports::ControlHost;
use crate::preset::effect::EffectPresetInternal;

use std::collections::BTreeMap;
use std::sync::Arc;

use super::GraphLayout;
use acacia_audio_core::{AudioClip, AudioError, AudioMemory};

/// Construction limits for each graph voice.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SourceGraphOptions {
    /// Render this many seconds after `finished` or key-off. Audible generators
    /// stop, granular voices release, and DSP/delays continue. This explicit
    /// duration also bounds feedback loops that would otherwise never finish.
    pub tail_seconds: f32,
    /// Maximum accepted controls, including future controls already read by
    /// the render thread. A full queue rejects a write without changing audio.
    pub control_capacity: u32,
}

impl Default for SourceGraphOptions {
    fn default() -> Self {
        Self {
            tail_seconds: 2.0,
            control_capacity: 256,
        }
    }
}

/// Immutable graph program and resolved assets. Each play constructs its own
/// mutable processors on the control thread. Cloning this handle shares only
/// the program and assets, never an oscillator phase, delay, or DSP instance.
#[derive(Debug, Clone)]
pub struct SourceGraph(
    #[cfg(feature = "test-support")] pub Arc<super::runtime::prepare::Program>,
    #[cfg(not(feature = "test-support"))] pub(crate) Arc<super::runtime::prepare::Program>,
);

impl<H: ControlHost> SourceGraphDefinition<H> {
    /// Prepare a graph for a mixer sample rate. Playback requires an `audio`
    /// output and optionally a `finished` trigger output. Without completion
    /// the graph plays until key-off or stop. Streamed clip voices cache a
    /// bounded opening before playback; later frames decode on the stream worker.
    pub fn prepare(
        &self,
        memory: &AudioMemory,
        processors: Option<&crate::processor::shared::AudioProcessors<H>>,
        sample_rate: u32,
        options: SourceGraphOptions,
        mut resolve: impl FnMut(&str) -> Option<Arc<AudioClip>>,
    ) -> Result<SourceGraph, AudioError> {
        let storage = super::runtime::prepare::storage::Storage::admit(self, memory)?;
        let effects = acacia_audio_core::memory::buffer::DspBuffer::try_from_fn(
            self.nodes.len(),
            memory,
            |index| match &self.nodes[index].kind {
                SourceGraphNodeKind::Effect { effect, .. } => effect
                    .resolve_parameters(
                        processors.map(|p| p as &dyn crate::processor::shared::DspLookup),
                    )
                    .map(Some),
                _ => Ok(None),
            },
        )?;
        let mut index = 0;
        let layout = self
            .validate_layout(|node| {
                let parameters = effects[index]
                    .as_ref()
                    .map_or(&[][..], |schema| schema.descriptors());
                index += 1;
                Ok(node.kind.input_pins_with(parameters))
            })
            .map_err(AudioError::InvalidGraph)?;
        let mut clips = BTreeMap::new();
        let layout = self
            .check_assets(layout, sample_rate, |key| {
                if let Some(clip) = clips.get(key) {
                    return Some(Arc::clone(clip));
                }
                let clip = resolve(key)?;
                clips.insert(key.to_owned(), Arc::clone(&clip));
                Some(clip)
            })
            .map_err(AudioError::InvalidGraph)?;
        super::runtime::prepare::Program::new(
            self,
            layout,
            sample_rate,
            options,
            clips,
            effects,
            storage.retained,
        )
        .map_err(AudioError::InvalidGraph)
        .map(|program| SourceGraph(Arc::new(program)))
    }
}

impl SourceGraph {
    pub fn sample_rate(&self) -> u32 {
        self.0.rate
    }
    pub fn layout(&self) -> &GraphLayout {
        &self.0.layout
    }
    pub fn options(&self) -> SourceGraphOptions {
        self.0.options
    }
}

pub trait SourceGraphInternal {
    fn clips(&self) -> impl Iterator<Item = &AudioClip>;
    fn has_streams(&self) -> bool;
    fn instantiate(
        &self,
        streams: Option<crate::stream::restart::GraphStreamContext<'_>>,
        memory: &AudioMemory,
    ) -> Result<Box<super::runtime::GraphRenderer>, AudioError>;
}
impl SourceGraphInternal for SourceGraph {
    fn clips(&self) -> impl Iterator<Item = &AudioClip> {
        self.0.clips()
    }
    fn has_streams(&self) -> bool {
        self.0.has_streams()
    }
    fn instantiate(
        &self,
        streams: Option<crate::stream::restart::GraphStreamContext<'_>>,
        memory: &AudioMemory,
    ) -> Result<Box<super::runtime::GraphRenderer>, AudioError> {
        self.0.instantiate(streams, memory)
    }
}
