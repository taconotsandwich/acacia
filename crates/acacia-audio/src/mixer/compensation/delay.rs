use super::MixBuffers;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) struct RouteKey {
    pub owner: u32,
    pub target: u32,
    pub tap: u8,
    pub epoch: u64,
}

#[derive(Debug, Default)]
pub(super) struct DelayLine {
    pub(super) key: Option<RouteKey>,
    pub(super) delay: usize,
    pub(super) cursor: usize,
}

impl DelayLine {
    pub fn reset(&mut self) {
        self.key = None;
    }

    pub fn mix(
        &mut self,
        memory: &mut [f32],
        key: RouteKey,
        delay: usize,
        buffers: MixBuffers<'_>,
    ) {
        if self.key != Some(key) || self.delay != delay {
            memory[..delay].fill(0.0);
            self.key = Some(key);
            self.delay = delay;
            self.cursor = 0;
        }
        for (input, output) in buffers.input.iter().zip(buffers.output) {
            let value = *input * buffers.gain;
            if delay == 0 {
                *output += value;
            } else {
                *output += memory[self.cursor];
                memory[self.cursor] = value;
                self.cursor += 1;
                if self.cursor == delay {
                    self.cursor = 0;
                }
            }
        }
    }
}
