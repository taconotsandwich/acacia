use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LoopMode {
    Once,
    Loop,
    PingPong,
}

impl LoopMode {
    /// Maps a raw time to a time inside a clip of `duration`.
    ///
    /// - **Once**: clamps to `[0, duration]`.
    /// - **Loop**: wraps with modulo (handles negative times).
    /// - **PingPong**: ping-pongs between `0` and `duration`.
    pub fn wrap(self, time: f32, duration: f32) -> f32 {
        if duration <= 0.0 {
            return 0.0;
        }

        match self {
            Self::Once => time.clamp(0.0, duration),
            Self::Loop => {
                let t = time % duration;
                if t < 0.0 { t + duration } else { t }
            }
            Self::PingPong => {
                let cycle = 2.0 * duration;
                let mut t = time % cycle;
                if t < 0.0 {
                    t += cycle;
                }
                if t <= duration { t } else { cycle - t }
            }
        }
    }
}
