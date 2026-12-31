use super::*;
use acacia_audio_voice::voice::granular::engine::GranulatorInternal;

impl GraphRenderer {
    pub fn is_pristine(&self) -> bool {
        self.pending.tick == 0 && self.tail_remaining.is_none() && self.pending.is_empty()
    }
    pub fn prepare_capture(&mut self) {
        self.pending.prepare_capture();
    }

    pub fn channels(&self) -> usize {
        self.channels
    }
    pub fn sample_rate(&self) -> u32 {
        self.rate
    }
    pub fn options(&self) -> crate::AudioSourceGraphOptions {
        self.program.options
    }
    /// Writes the next frame into `output`, one sample per channel of the
    /// graph, and returns whether the graph ended and the frames its clips
    /// lacked. Channels past the graph's own are silent.
    pub fn sample(&mut self, dsp_sample: u64, playback_rate: f32, output: &mut [f32]) -> (bool, u64) {
        if self.tail_remaining == Some(0) {
            output.fill(0.0);
            return (true, 0);
        }
        self.pending.apply(dsp_sample, &mut self.input_values);
        let draining = self.tail_remaining.is_some();
        for &index in &self.delays {
            let node = &self.nodes[index];
            if let NodeState::Delay(history) = &node.state {
                history.read_into(&mut self.values[node.outputs[0]]);
            }
        }
        let mut underruns = 0u64;
        for &index in &self.order {
            let node = &mut self.nodes[index];
            if matches!(node.state, NodeState::Delay(_)) {
                continue;
            }
            let missing = execute(
                node,
                &mut self.values,
                &self.input_values,
                self.rate,
                dsp_sample,
                playback_rate,
                draining,
            );
            underruns = underruns.saturating_add(missing);
        }
        for &index in &self.delays {
            let node = &mut self.nodes[index];
            if let NodeState::Delay(history) = &mut node.state {
                history.push(&self.values[node.inputs[0].expect("validated delay input")]);
            }
        }
        for (value, signal) in self.input_values.iter_mut().zip(&self.input_signals) {
            if *signal == AudioGraphSignal::Trigger {
                *value = Sample::Trigger(false);
            }
        }
        if let Some(remaining) = &mut self.tail_remaining {
            *remaining = remaining.saturating_sub(1);
        } else if self.completion.is_some_and(|slot| self.values[slot].boolean()) {
            self.begin_tail();
        }
        self.values[self.output].audio_into(output);
        (self.tail_remaining == Some(0), underruns)
    }

    pub fn begin_tail(&mut self) {
        if self.tail_remaining.is_some() {
            return;
        }
        for node in &mut self.nodes {
            match &mut node.state {
                NodeState::Clip { clip, .. } => clip.stop(),
                NodeState::Granular { source, .. } => source.key_off(),
                _ => {}
            }
        }
        self.tail_remaining = Some(self.tail_limit);
    }
}

/// What a node puts on its second output.
#[derive(Clone, Copy)]
enum Completion {
    Trigger(bool),
    Float(f32),
}

fn connected(inputs: &[Option<usize>], index: usize) -> Option<usize> {
    inputs.get(index).copied().flatten()
}

fn float(inputs: &[Option<usize>], values: &[Sample], index: usize, default: f32) -> f32 {
    connected(inputs, index).map_or(default, |slot| values[slot].float())
}

fn trigger(inputs: &[Option<usize>], values: &[Sample], index: usize) -> bool {
    connected(inputs, index).is_some_and(|slot| values[slot].boolean())
}

/// The frame of an audio slot. Only the channels of its pin are ever written,
/// so the rest of the frame stays zero.
fn frame(sample: &mut Sample) -> &mut [f32; acacia_audio_core::MAX_AUDIO_CHANNELS] {
    if !matches!(sample, Sample::Audio(_)) {
        *sample = Sample::Audio([0.0; acacia_audio_core::MAX_AUDIO_CHANNELS]);
    }
    match sample {
        Sample::Audio(frame) => frame,
        _ => unreachable!("the slot was made an audio frame above"),
    }
}

/// Copies a value without moving a whole audio frame for a scalar.
fn assign(target: &mut Sample, source: &Sample) {
    match source {
        Sample::Audio(_) => *target = *source,
        Sample::Float(value) => *target = Sample::Float(*value),
        Sample::Integer(value) => *target = Sample::Integer(*value),
        Sample::Boolean(value) => *target = Sample::Boolean(*value),
        Sample::Trigger(value) => *target = Sample::Trigger(*value),
    }
}

/// Copies the first `channels` samples of the audio on `input` into the frame
/// of `output`, or silence when nothing is connected.
fn copy_audio(values: &mut [Sample], input: Option<usize>, output: usize, channels: usize) {
    match input {
        Some(input) if input == output => {}
        Some(input) => {
            let [source, target] = values.get_disjoint_mut([input, output]).expect("validated graph slots");
            let target = &mut frame(target)[..channels];
            match source {
                Sample::Audio(source) => target.copy_from_slice(&source[..channels]),
                _ => target.fill(0.0),
            }
        }
        None => frame(&mut values[output])[..channels].fill(0.0),
    }
}

/// Runs one node for one sample, writes its outputs into `values` and returns
/// the frames its clip could not supply.
fn execute(
    node: &mut Node,
    values: &mut [Sample],
    graph_inputs: &[Sample],
    rate: u32,
    dsp_sample: u64,
    playback_rate: f32,
    draining: bool,
) -> u64 {
    let Node { inputs, outputs, state } = node;
    let inputs: &[Option<usize>] = inputs;
    let output = outputs[0];
    let mut completion = Completion::Trigger(false);
    let mut underruns = 0;
    match state {
        NodeState::Input(index) => assign(&mut values[output], &graph_inputs[*index]),
        NodeState::Constant(value) => assign(&mut values[output], &(*value).into()),
        NodeState::Oscillator { source, options } => {
            if trigger(inputs, values, 1) {
                *source = acacia_audio_voice::voice::oscillator::Oscillator::new(*options);
            }
            let mut current = *options;
            current.frequency = f64::from(float(inputs, values, 0, options.frequency as f32).max(0.0));
            source.set_options(current);
            let value = source.sample(rate, playback_rate);
            completion = Completion::Float(value);
            frame(&mut values[output])[0] = if draining { 0.0 } else { value };
        }
        NodeState::Clip { clip, channels } => {
            if !draining && trigger(inputs, values, 0) {
                clip.restart();
            }
            if trigger(inputs, values, 1) {
                clip.stop();
            }
            let rate = float(inputs, values, 2, 1.0).max(0.0) * playback_rate;
            let (ended, missing) = clip.sample(dsp_sample, rate, &mut frame(&mut values[output])[..*channels]);
            underruns = missing;
            completion = Completion::Trigger(ended);
        }
        NodeState::Granular { source, playing } => {
            if !draining && trigger(inputs, values, 0) {
                source.restart();
                *playing = true;
            }
            if trigger(inputs, values, 1) {
                source.key_off();
            }
            if *playing {
                if inputs[2].is_some() {
                    source.seek(
                        f64::from(float(inputs, values, 2, 0.0)).clamp(0.0, source.duration()),
                        0.0,
                        rate,
                    );
                }
                let mut options = source.options();
                options.grain_pitch = float(inputs, values, 3, options.grain_pitch).clamp(-4.0, 4.0);
                options.grains_per_second = float(inputs, values, 4, options.grains_per_second).clamp(0.0, 1000.0);
                source.set_options(options);
                let value = source.sample(rate, playback_rate);
                let ended = source.finished();
                *playing &= !ended;
                completion = Completion::Trigger(ended);
                frame(&mut values[output])[..value.len()].copy_from_slice(&value);
            } else {
                frame(&mut values[output]).fill(0.0);
            }
        }
        NodeState::Effect {
            effect,
            channels,
            bypass,
        } => {
            let mut pin = 1;
            for index in 0..effect.params().len() {
                if matches!(
                    effect.params()[index].shape,
                    acacia_audio_effects::AudioEffectParameterShape::Data { .. }
                ) {
                    continue;
                }
                if let Some(input) = inputs[pin] {
                    let target = match &values[input] {
                        Sample::Float(value) => acacia_audio_effects::AudioEffectParameterValue::Float(*value),
                        Sample::Integer(value) => acacia_audio_effects::AudioEffectParameterValue::Integer(*value),
                        Sample::Boolean(value) => acacia_audio_effects::AudioEffectParameterValue::Boolean(*value),
                        _ => unreachable!("validated scalar effect pin"),
                    };
                    if let Ok(target) = acacia_audio_effects::engine::clamp_value(&effect.params()[index], target)
                        && effect.param(index).as_ref() != Some(&target)
                    {
                        effect.set_param(index, target);
                    }
                }
                pin += 1;
            }
            copy_audio(values, connected(inputs, 0), output, *channels);
            let value = &mut frame(&mut values[output])[..*channels];
            if !*bypass {
                effect.process(value, 1, *channels, rate, None);
            }
            for sample in value {
                *sample = finite(*sample);
            }
        }
        NodeState::Gain { gain, channels } => {
            let gain = float(inputs, values, 1, *gain);
            copy_audio(values, connected(inputs, 0), output, *channels);
            for sample in &mut frame(&mut values[output])[..*channels] {
                *sample = finite(*sample * gain);
            }
        }
        NodeState::Mix { channels } => {
            frame(&mut values[output])[..*channels].fill(0.0);
            for input in inputs.iter().flatten().filter(|input| **input != output) {
                let [source, target] = values
                    .get_disjoint_mut([*input, output])
                    .expect("validated graph slots");
                if let Sample::Audio(source) = source {
                    for (sample, next) in frame(target)[..*channels].iter_mut().zip(&source[..*channels]) {
                        *sample += *next;
                    }
                }
            }
            for sample in &mut frame(&mut values[output])[..*channels] {
                *sample = finite(*sample);
            }
        }
        NodeState::Math(operation) => {
            let (a, b) = (float(inputs, values, 0, 0.0), float(inputs, values, 1, 0.0));
            values[output] = Sample::Float(finite(match operation {
                GraphMath::Add => a + b,
                GraphMath::Subtract => a - b,
                GraphMath::Multiply => a * b,
                GraphMath::Divide => {
                    if b == 0.0 {
                        0.0
                    } else {
                        a / b
                    }
                }
                GraphMath::Minimum => a.min(b),
                GraphMath::Maximum => a.max(b),
            }));
        }
        NodeState::Greater => {
            values[output] = Sample::Boolean(float(inputs, values, 0, 0.0) > float(inputs, values, 1, 0.0));
        }
        NodeState::Select => {
            let chosen = if trigger(inputs, values, 0) { 1 } else { 2 };
            match connected(inputs, chosen) {
                Some(input) if input == output => {}
                Some(input) => {
                    let [source, target] = values.get_disjoint_mut([input, output]).expect("validated graph slots");
                    assign(target, source);
                }
                None => values[output] = Sample::Float(0.0),
            }
        }
        NodeState::Delay(_) => unreachable!("delay state is read before the node pass"),
        NodeState::OnStart(started) => {
            values[output] = Sample::Trigger(!*started);
            *started = true;
        }
        NodeState::Interval { period, phase } => {
            if trigger(inputs, values, 1) {
                *phase = 0.0;
            }
            let mut value = false;
            if connected(inputs, 0).is_none_or(|slot| values[slot].boolean()) {
                value = *phase >= *period;
                if value {
                    *phase %= *period;
                }
                *phase += 1.0;
            }
            values[output] = Sample::Trigger(value);
        }
        NodeState::TriggerMerge => {
            values[output] = Sample::Trigger((0..inputs.len()).any(|index| trigger(inputs, values, index)));
        }
        NodeState::TriggerGate => {
            values[output] = Sample::Trigger(trigger(inputs, values, 0) && trigger(inputs, values, 1));
        }
        NodeState::SampleHold { value, .. } => {
            if trigger(inputs, values, 1)
                && let Some(input) = connected(inputs, 0)
            {
                assign(value, &values[input]);
            }
            assign(&mut values[output], value);
        }
        NodeState::Wind(wind) => {
            let options = wind.options();
            let (speed, intensity) = (
                float(inputs, values, 0, options.speed),
                float(inputs, values, 1, options.intensity),
            );
            frame(&mut values[output])[0] = wind.sample(speed, intensity, playback_rate, draining);
        }
        NodeState::Modal(modal) => {
            if !draining && trigger(inputs, values, 0) {
                modal.strike(float(inputs, values, 1, 1.0));
            }
            let (value, ended) = modal.sample(playback_rate);
            completion = Completion::Trigger(ended);
            frame(&mut values[output])[0] = value;
        }
    }
    if let Some(second) = outputs.get(1) {
        values[*second] = match completion {
            Completion::Trigger(value) => Sample::Trigger(value),
            Completion::Float(value) => Sample::Float(value),
        };
    }
    underruns
}

#[cfg(test)]
#[path = "../tests/source_graph/runtime/render.rs"]
mod tests;
