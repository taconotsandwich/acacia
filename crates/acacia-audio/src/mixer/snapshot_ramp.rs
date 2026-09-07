#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SnapshotRamp {
    pub from_db: f32,
    pub to_db: f32,
    pub start_sample: u64,
    pub end_sample: u64,
    pub shape: crate::FadeShape,
}

impl SnapshotRamp {
    pub(crate) fn gain_at(self, sample: u64) -> f32 {
        let db = if sample >= self.end_sample {
            self.to_db
        } else if sample <= self.start_sample {
            self.from_db
        } else {
            let weight =
                (sample - self.start_sample) as f64 / (self.end_sample - self.start_sample) as f64;
            self.from_db + (self.to_db - self.from_db) * self.shape.sample(weight as f32)
        };
        if db == 0.0 {
            1.0
        } else {
            crate::config::db_to_linear(db)
        }
    }
}
