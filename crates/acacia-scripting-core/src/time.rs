use acacia_ecs::resource::Resource;

/// Engine time state accessible via FFI.
pub struct TimeResource {
    pub elapsed: f64,
    pub delta_time: f32,
    pub fixed_delta_time: f32,
    pub frame_count: u64,
    pub scale: f32,
}

impl Default for TimeResource {
    fn default() -> Self {
        Self {
            elapsed: 0.0,
            delta_time: 0.0,
            fixed_delta_time: acacia_ecs::DEFAULT_FIXED_DELTA_SECS,
            frame_count: 0,
            scale: 1.0,
        }
    }
}

impl Resource for TimeResource {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_values() {
        let t = TimeResource::default();
        assert_eq!(t.elapsed, 0.0);
        assert_eq!(t.delta_time, 0.0);
        assert_eq!(t.fixed_delta_time, acacia_ecs::DEFAULT_FIXED_DELTA_SECS);
        assert_eq!(t.frame_count, 0);
        assert_eq!(t.scale, 1.0);
    }
}
