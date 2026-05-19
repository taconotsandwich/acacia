use crate::BusId;

#[derive(Debug, Clone)]
pub struct Bus {
    pub id: BusId,
    pub name: String,
    pub parent: Option<BusId>,
    pub children: Vec<BusId>,
    pub volume: f32,
    pub muted: bool,
    pub paused: bool,
    pub mix_buffer: Vec<f32>,
}

impl Bus {
    pub fn new(id: BusId, name: String, parent: Option<BusId>, buffer_size: usize) -> Self {
        Self {
            id,
            name,
            parent,
            children: Vec::new(),
            volume: 1.0,
            muted: false,
            paused: false,
            mix_buffer: vec![0.0; buffer_size],
        }
    }

    /// Apply gain to the mix buffer in-place.
    pub fn apply_gain(&mut self, gain: f32) {
        for sample in &mut self.mix_buffer {
            *sample *= gain;
        }
    }

    /// Add samples from `source` into the mix buffer.
    pub fn mix_add(&mut self, source: &[f32]) {
        for (dst, src) in self.mix_buffer.iter_mut().zip(source.iter()) {
            *dst += *src;
        }
    }

    /// Zero-fill the mix buffer.
    pub fn clear_buffer(&mut self) {
        for sample in &mut self.mix_buffer {
            *sample = 0.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bus_construction() {
        let bus = Bus::new(BusId(0), "Master".into(), None, 1024);
        assert_eq!(bus.id, BusId(0));
        assert_eq!(bus.name, "Master");
        assert!(bus.parent.is_none());
        assert!(bus.children.is_empty());
        assert_eq!(bus.volume, 1.0);
        assert!(!bus.muted);
        assert!(!bus.paused);
        assert_eq!(bus.mix_buffer.len(), 1024);
    }

    #[test]
    fn apply_gain_scales_buffer() {
        let mut bus = Bus::new(BusId(0), "Test".into(), None, 4);
        bus.mix_buffer = vec![1.0, 0.5, -0.5, -1.0];
        bus.apply_gain(0.5);
        assert_eq!(bus.mix_buffer, vec![0.5, 0.25, -0.25, -0.5]);
    }

    #[test]
    fn apply_gain_zero_silences() {
        let mut bus = Bus::new(BusId(0), "Test".into(), None, 4);
        bus.mix_buffer = vec![1.0, 0.5, -0.5, -1.0];
        bus.apply_gain(0.0);
        assert_eq!(bus.mix_buffer, vec![0.0, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn mix_add_sums_samples() {
        let mut bus = Bus::new(BusId(0), "Test".into(), None, 4);
        bus.mix_buffer = vec![0.1, 0.2, 0.3, 0.4];
        let source = [0.5, 0.5, 0.5, 0.5];
        bus.mix_add(&source);
        for (i, &expected) in [0.6, 0.7, 0.8, 0.9].iter().enumerate() {
            assert!((bus.mix_buffer[i] - expected).abs() < 1e-6);
        }
    }

    #[test]
    fn mix_add_shorter_source() {
        let mut bus = Bus::new(BusId(0), "Test".into(), None, 4);
        bus.mix_buffer = vec![1.0, 1.0, 1.0, 1.0];
        let source = [0.5, 0.5];
        bus.mix_add(&source);
        assert!((bus.mix_buffer[0] - 1.5).abs() < 1e-6);
        assert!((bus.mix_buffer[1] - 1.5).abs() < 1e-6);
        assert!((bus.mix_buffer[2] - 1.0).abs() < 1e-6);
        assert!((bus.mix_buffer[3] - 1.0).abs() < 1e-6);
    }

    #[test]
    fn clear_buffer_zeros() {
        let mut bus = Bus::new(BusId(0), "Test".into(), None, 4);
        bus.mix_buffer = vec![1.0, 2.0, 3.0, 4.0];
        bus.clear_buffer();
        assert_eq!(bus.mix_buffer, vec![0.0, 0.0, 0.0, 0.0]);
    }
}
