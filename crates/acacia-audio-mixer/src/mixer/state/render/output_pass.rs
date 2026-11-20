use super::*;

impl MixerEngine {
    /// Copy the master bus into the device buffer, silencing non-finite samples.
    pub(super) fn render_output_pass(&self, output: &mut [f32], sample_count: usize) {
        let master_index = self
            .graph
            .buses
            .iter()
            .position(|bus| bus.id == self.master_id)
            .unwrap_or(0);
        let master = &self.graph.buses[master_index].mix_buffer[..sample_count];
        for (out_sample, mixed) in output.iter_mut().zip(master) {
            let value = *mixed * self.master_volume;
            *out_sample = if value.is_finite() { value } else { 0.0 };
        }
    }
}
