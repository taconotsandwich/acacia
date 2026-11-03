use super::*;

impl MixerEngine {
    /// Run the summed voices through the bus graph.
    pub(super) fn render_bus_pass(
        &mut self,
        frames: usize,
        channels: usize,
        sample_rate: u32,
        dispatch_sample: u64,
    ) {
        self.graph.process(
            frames,
            channels,
            sample_rate,
            dispatch_sample,
            self.compensation.as_deref_mut(),
        );
    }
}
