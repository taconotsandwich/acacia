//! Building, reading and writing a graph definition. Scripts load a definition
//! as an asset and prepare it; the editor, the importers and the C ABI write
//! one.

use std::collections::BTreeMap;

use acacia_audio_clock::ports::ControlHost;
use acacia_audio_core::GraphError;

use crate::definition::{AudioSourceGraphDefinition, SourceGraphNodeKind};
use crate::{AudioGraphLayout, AudioGraphPin, GraphComposition, GraphPreset};

pub trait SourceGraphDefinitionInternal: Sized {
    /// What the effects of the definition's nodes are prepared for.
    type Host: ControlHost;

    /// Add a node.
    fn node(&mut self, id: u32, kind: SourceGraphNodeKind<Self::Host>) -> &mut Self;

    /// Connect an output pin to an input pin.
    fn connect(&mut self, from: AudioGraphPin, to: AudioGraphPin) -> &mut Self;

    /// Name `source` as an output of the graph.
    fn output(&mut self, name: impl Into<String>, source: AudioGraphPin) -> &mut Self;

    /// Copy a definition with checked input defaults. The original definition
    /// and already prepared programs keep their previous values.
    fn with_preset(&self, preset: &GraphPreset) -> Result<Self, GraphError>;

    /// Insert independent nodes from a reusable definition. Bound inputs read
    /// parent output pins; unbound value/trigger inputs become `namespace.name`.
    /// Audio inputs require bindings. Presets cannot also have a connection.
    /// The parent may still be under construction; validate it before preparing.
    /// Any composition error leaves the parent unchanged.
    fn compose(
        &mut self,
        namespace: &str,
        subgraph: &Self,
        bindings: &BTreeMap<String, AudioGraphPin>,
        preset: &GraphPreset,
    ) -> Result<GraphComposition, GraphError>;

    /// How many channels the `audio` output carries.
    fn audio_output_channels(&self) -> Result<u16, GraphError>;

    /// The pins and execution order, without the processors a node may name.
    fn structure_layout(&self) -> Result<AudioGraphLayout, GraphError>;

    /// The same definition for another host.
    fn rehost<T: ControlHost>(self) -> AudioSourceGraphDefinition<T>;

    /// Decode the binary form and check its structure.
    fn from_runtime_bytes(bytes: &[u8]) -> Result<Self, GraphError>;

    /// Check the structure and encode the binary form.
    fn to_runtime_bytes(&self) -> Result<Vec<u8>, GraphError>;
}

impl<H: ControlHost> SourceGraphDefinitionInternal for AudioSourceGraphDefinition<H> {
    type Host = H;

    fn node(&mut self, id: u32, kind: SourceGraphNodeKind<H>) -> &mut Self {
        AudioSourceGraphDefinition::<H>::node(self, id, kind)
    }

    fn connect(&mut self, from: AudioGraphPin, to: AudioGraphPin) -> &mut Self {
        AudioSourceGraphDefinition::<H>::connect(self, from, to)
    }

    fn output(&mut self, name: impl Into<String>, source: AudioGraphPin) -> &mut Self {
        AudioSourceGraphDefinition::<H>::output(self, name, source)
    }

    fn with_preset(&self, preset: &GraphPreset) -> Result<Self, GraphError> {
        AudioSourceGraphDefinition::<H>::with_preset(self, preset)
    }

    fn compose(
        &mut self,
        namespace: &str,
        subgraph: &Self,
        bindings: &BTreeMap<String, AudioGraphPin>,
        preset: &GraphPreset,
    ) -> Result<GraphComposition, GraphError> {
        AudioSourceGraphDefinition::<H>::compose(self, namespace, subgraph, bindings, preset)
    }

    fn audio_output_channels(&self) -> Result<u16, GraphError> {
        AudioSourceGraphDefinition::<H>::audio_output_channels(self)
    }

    fn structure_layout(&self) -> Result<AudioGraphLayout, GraphError> {
        AudioSourceGraphDefinition::<H>::structure_layout(self)
    }

    fn rehost<T: ControlHost>(self) -> AudioSourceGraphDefinition<T> {
        AudioSourceGraphDefinition::<H>::rehost(self)
    }

    fn from_runtime_bytes(bytes: &[u8]) -> Result<Self, GraphError> {
        AudioSourceGraphDefinition::<H>::from_runtime_bytes(bytes)
    }

    fn to_runtime_bytes(&self) -> Result<Vec<u8>, GraphError> {
        AudioSourceGraphDefinition::<H>::to_runtime_bytes(self)
    }
}
