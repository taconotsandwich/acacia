use super::*;
use acacia_audio_voice::voice::granular::engine::GranulatorInternal;

impl GraphRenderer {
    pub fn is_pristine(&self) -> bool {
        self.pending.tick == 0 && self.tail_remaining.is_none() && self.pending.is_empty()
    }
    test_access! {
        pub fn prepare_capture(&mut self) {
            self.pending.prepare_capture();
        }
    }

    pub fn channels(&self) -> usize {
        self.channels
    }
    pub fn sample_rate(&self) -> u32 {
        self.rate
    }
    pub fn options(&self) -> crate::SourceGraphOptions {
        self.program.options
    }
    test_access! {

        pub(crate) fn sample(
            &mut self,
            dsp_sample: u64,
            playback_rate: f32,
        ) -> ([f32; acacia_audio_core::MAX_AUDIO_CHANNELS], bool, u64) {
            if self.tail_remaining == Some(0) {
                return ([0.0; acacia_audio_core::MAX_AUDIO_CHANNELS], true, 0);
            }
            self.pending.apply(dsp_sample, &mut self.input_values);
            let draining = self.tail_remaining.is_some();
            for &index in &self.delays {
                let node = &self.nodes[index];
                if let NodeState::Delay(history) = &node.state {
                    self.values[node.outputs[0]] = history.read();
                }
            }
            let mut underruns = 0u64;
            for &index in &self.order {
                let node = &mut self.nodes[index];
                if matches!(node.state, NodeState::Delay(_)) {
                    continue;
                }
                let (value, finished, missing) = execute(
                    node,
                    &self.values,
                    &self.input_values,
                    self.rate,
                    dsp_sample,
                    playback_rate,
                    draining,
                );
                underruns = underruns.saturating_add(missing);
                self.values[node.outputs[0]] = value;
                if node.outputs.len() > 1 {
                    self.values[node.outputs[1]] = finished;
                }
            }
            for &index in &self.delays {
                let node = &mut self.nodes[index];
                if let NodeState::Delay(history) = &mut node.state {
                    history.push(self.values[node.inputs[0].expect("validated delay input")]);
                }
            }
            for (value, signal) in self.input_values.iter_mut().zip(&self.input_signals) {
                if *signal == GraphSignal::Trigger {
                    *value = Sample::Trigger(false);
                }
            }
            if let Some(remaining) = &mut self.tail_remaining {
                *remaining = remaining.saturating_sub(1);
            } else if self
                .completion
                .is_some_and(|slot| self.values[slot].boolean())
            {
                self.begin_tail();
            }
            (
                self.values[self.output].audio(),
                self.tail_remaining == Some(0),
                underruns,
            )
        }
    }

    test_access! {

        pub fn begin_tail(&mut self) {
            if self.tail_remaining.is_some() {
                return;
            }
            for node in &mut self.nodes {
                match &mut node.state {
                    NodeState::Clip(clip) => clip.stop(),
                    NodeState::Granular { source, .. } => source.key_off(),
                    _ => {}
                }
            }
            self.tail_remaining = Some(self.tail_limit);
        }
    }
}

fn execute(
    node: &mut Node,
    values: &[Sample],
    inputs: &[Sample],
    rate: u32,
    dsp_sample: u64,
    playback_rate: f32,
    draining: bool,
) -> (Sample, Sample, u64) {
    let read = |index: usize, default: Sample| {
        node.inputs
            .get(index)
            .copied()
            .flatten()
            .map_or(default, |slot| values[slot])
    };
    let float = |index, default| read(index, Sample::Float(default)).float();
    let trigger = |index| read(index, Sample::Trigger(false)).boolean();
    let audio = |index| {
        read(
            index,
            Sample::Audio([0.0; acacia_audio_core::MAX_AUDIO_CHANNELS]),
        )
        .audio()
    };
    let mut finished = Sample::Trigger(false);
    let mut underruns = 0;
    let value = match &mut node.state {
        NodeState::Input(index) => inputs[*index],
        NodeState::Constant(value) => (*value).into(),
        NodeState::Oscillator { source, options } => {
            if trigger(1) {
                *source = acacia_audio_voice::voice::oscillator::Oscillator::new(*options);
            }
            let mut current = *options;
            current.frequency = f64::from(float(0, options.frequency as f32).max(0.0));
            source.set_options(current);
            let value = source.sample(rate, playback_rate);
            finished = Sample::Float(value);
            Sample::from_audio(&[if draining { 0.0 } else { value }])
        }
        NodeState::Clip(clip) => {
            if !draining && trigger(0) {
                clip.restart();
            }
            if trigger(1) {
                clip.stop();
            }
            let (value, ended, missing) =
                clip.sample(dsp_sample, float(2, 1.0).max(0.0) * playback_rate);
            underruns = missing;
            finished = Sample::Trigger(ended);
            Sample::Audio(value)
        }
        NodeState::Granular { source, playing } => {
            if !draining && trigger(0) {
                source.restart();
                *playing = true;
            }
            if trigger(1) {
                source.key_off();
            }
            if !*playing {
                return (
                    Sample::Audio([0.0; acacia_audio_core::MAX_AUDIO_CHANNELS]),
                    finished,
                    0,
                );
            }
            if node.inputs[2].is_some() {
                source.seek(
                    f64::from(float(2, 0.0)).clamp(0.0, source.duration()),
                    0.0,
                    rate,
                );
            }
            let mut options = source.options();
            options.grain_pitch = float(3, options.grain_pitch).clamp(-4.0, 4.0);
            options.grains_per_second = float(4, options.grains_per_second).clamp(0.0, 1000.0);
            source.set_options(options);
            let value = source.sample(rate, playback_rate);
            let ended = source.finished();
            *playing &= !ended;
            finished = Sample::Trigger(ended);
            Sample::from_audio(&value)
        }
        NodeState::Effect {
            effect,
            channels,
            bypass,
        } => {
            let mut value = audio(0);
            let mut pin = 1;
            for index in 0..effect.params().len() {
                if matches!(
                    effect.params()[index].kind,
                    acacia_audio_effects::DspParamKind::Data { .. }
                ) {
                    continue;
                }
                if let Some(input) = node.inputs[pin] {
                    let target = match values[input] {
                        Sample::Float(value) => acacia_audio_effects::DspValue::Float(value),
                        Sample::Integer(value) => acacia_audio_effects::DspValue::Integer(value),
                        Sample::Boolean(value) => acacia_audio_effects::DspValue::Boolean(value),
                        _ => unreachable!("validated scalar effect pin"),
                    };
                    if let Ok(target) = effect.params()[index].clamp(target)
                        && effect.param(index).as_ref() != Some(&target)
                    {
                        effect.set_param(index, target);
                    }
                }
                pin += 1;
            }
            if !*bypass {
                effect.process(&mut value[..*channels], 1, *channels, rate, None);
            }
            for sample in &mut value[..*channels] {
                *sample = finite(*sample);
            }
            Sample::Audio(value)
        }
        NodeState::Gain { gain, channels } => {
            let gain = float(1, *gain);
            let mut value = audio(0);
            for sample in &mut value[..*channels] {
                *sample = finite(*sample * gain);
            }
            Sample::Audio(value)
        }
        NodeState::Mix { channels } => {
            let mut value = [0.0; acacia_audio_core::MAX_AUDIO_CHANNELS];
            for index in 0..node.inputs.len() {
                let next = audio(index);
                for (sample, next) in value[..*channels].iter_mut().zip(next) {
                    *sample += next;
                }
            }
            for sample in &mut value[..*channels] {
                *sample = finite(*sample);
            }
            Sample::Audio(value)
        }
        NodeState::Math(operation) => {
            let (a, b) = (float(0, 0.0), float(1, 0.0));
            Sample::Float(finite(match operation {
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
            }))
        }
        NodeState::Greater => Sample::Boolean(float(0, 0.0) > float(1, 0.0)),
        NodeState::Select => read(if trigger(0) { 1 } else { 2 }, Sample::Float(0.0)),
        NodeState::Delay(_) => unreachable!("delay state is read before the node pass"),
        NodeState::OnStart(started) => {
            let value = !*started;
            *started = true;
            Sample::Trigger(value)
        }
        NodeState::Interval { period, phase } => {
            if trigger(1) {
                *phase = 0.0;
            }
            let mut value = false;
            if read(0, Sample::Boolean(true)).boolean() {
                value = *phase >= *period;
                if value {
                    *phase %= *period;
                }
                *phase += 1.0;
            }
            Sample::Trigger(value)
        }
        NodeState::TriggerMerge => Sample::Trigger((0..node.inputs.len()).any(trigger)),
        NodeState::TriggerGate => Sample::Trigger(trigger(0) && trigger(1)),
        NodeState::SampleHold { value, .. } => {
            if trigger(1) {
                **value = read(0, **value);
            }
            **value
        }
        NodeState::Wind(wind) => {
            let options = wind.options();
            let (speed, intensity) = (float(0, options.speed), float(1, options.intensity));
            Sample::from_audio(&[wind.sample(speed, intensity, playback_rate, draining)])
        }
        NodeState::Modal(modal) => {
            if !draining && trigger(0) {
                modal.strike(float(1, 1.0));
            }
            let (value, ended) = modal.sample(playback_rate);
            finished = Sample::Trigger(ended);
            Sample::from_audio(&[value])
        }
    };
    (value, finished, underruns)
}
