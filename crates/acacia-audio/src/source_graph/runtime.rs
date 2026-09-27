use super::{GraphError, GraphSignal, GraphValue, SourceGraphDefinition, SourceGraphNodeKind};
use crate::{AudioClip, DspEffect, GraphMath};
use std::collections::BTreeMap;
use std::sync::Arc;

pub(crate) mod controls;
pub(crate) mod prepare;
mod render;
pub mod replacement;
pub(crate) mod replacement_control;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Sample {
    Audio([f32; 2]),
    Float(f32),
    Integer(i32),
    Boolean(bool),
    Trigger(bool),
}

impl Sample {
    fn zero(signal: GraphSignal) -> Self {
        match signal {
            GraphSignal::Audio { .. } => Self::Audio([0.0; 2]),
            GraphSignal::Float => Self::Float(0.0),
            GraphSignal::Integer => Self::Integer(0),
            GraphSignal::Boolean => Self::Boolean(false),
            GraphSignal::Trigger => Self::Trigger(false),
        }
    }
    fn float(self) -> f32 {
        if let Self::Float(value) = self {
            value
        } else {
            0.0
        }
    }
    fn boolean(self) -> bool {
        matches!(self, Self::Boolean(true) | Self::Trigger(true))
    }
    fn audio(self) -> [f32; 2] {
        if let Self::Audio(value) = self {
            value
        } else {
            [0.0; 2]
        }
    }
}

impl From<GraphValue> for Sample {
    fn from(value: GraphValue) -> Self {
        match value {
            GraphValue::Float(value) => Self::Float(value),
            GraphValue::Integer(value) => Self::Integer(value),
            GraphValue::Boolean(value) => Self::Boolean(value),
        }
    }
}

#[derive(Debug)]
struct Node {
    inputs: Box<[Option<usize>]>,
    outputs: Box<[usize]>,
    state: NodeState,
}

#[derive(Debug)]
enum NodeState {
    Input(usize),
    Constant(Sample),
    Oscillator {
        source: crate::voice::oscillator::Oscillator,
        options: crate::OscillatorOptions,
    },
    Clip(Box<crate::mixer::state::GraphClip>),
    Granular {
        source: Box<crate::voice::granular::Granulator>,
        playing: bool,
    },
    Effect {
        effect: Box<dyn DspEffect>,
        channels: usize,
        bypass: bool,
    },
    Gain(f32),
    Mix,
    Math(GraphMath),
    Greater,
    Select,
    Delay {
        history: Box<[Sample]>,
        cursor: usize,
    },
    OnStart(bool),
    Interval {
        period: f64,
        phase: f64,
    },
    TriggerMerge,
    TriggerGate,
    SampleHold(Sample),
}

/// All buffers and processors are constructed off the render thread. Every
/// edge carries one sample so feedback and value-rate modulation use the same
/// timing regardless of the host's callback size.
#[derive(Debug)]
pub struct GraphRenderer {
    nodes: Box<[Node]>,
    order: Box<[usize]>,
    delays: Box<[usize]>,
    values: Box<[Sample]>,
    input_values: Box<[Sample]>,
    input_signals: Box<[GraphSignal]>,
    output: usize,
    completion: Option<usize>,
    channels: usize,
    rate: u32,
    tail_limit: u64,
    tail_remaining: Option<u64>,
    pending: controls::PendingControls,
    pub(crate) control: Option<controls::GraphControl>,
}

fn finite(value: f32) -> f32 {
    if value.is_finite() { value } else { 0.0 }
}
