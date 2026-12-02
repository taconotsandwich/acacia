use super::LengthPercentage;
use serde::{Deserialize, Serialize};

// Taffy's explicit grid extent. Reject larger templates instead of truncating them.
pub const MAX_GRID_TRACKS: usize = 10_000;
pub const MAX_GRID_TRACK_NODES: usize = u16::MAX as usize;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum TrackBreadth {
    Px(f32),
    Percent(f32),
    Fr(f32),
    MinContent,
    MaxContent,
    Auto,
    FitContent(LengthPercentage),
}

impl TrackBreadth {
    fn fixed(self) -> bool {
        matches!(self, Self::Px(_) | Self::Percent(_))
    }
}

/// The minimum and maximum sizing functions shared by explicit and implicit tracks.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TrackSize {
    pub min: TrackBreadth,
    pub max: TrackBreadth,
}

impl TrackSize {
    pub fn single(value: TrackBreadth) -> Self {
        Self {
            min: if matches!(value, TrackBreadth::Fr(_) | TrackBreadth::FitContent(_)) {
                TrackBreadth::Auto
            } else {
                value
            },
            max: value,
        }
    }

    pub fn minmax(min: TrackBreadth, max: TrackBreadth) -> Option<Self> {
        if matches!(min, TrackBreadth::Fr(_) | TrackBreadth::FitContent(_))
            || matches!(max, TrackBreadth::FitContent(_))
        {
            return None;
        }
        Some(Self { min, max })
    }

    fn fixed(self) -> bool {
        self.min.fixed() || self.max.fixed()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrackRepeat {
    Count(u16),
    AutoFill,
    AutoFit,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum TrackComponent {
    Single(TrackSize),
    Repeat { count: TrackRepeat, tracks: Vec<TrackSize> },
    LineNames(Vec<String>),
}

/// Validate the shared template grammar without expanding fixed repetitions.
pub fn valid_track_template(components: &[TrackComponent]) -> bool {
    let mut auto_repeats = 0;
    let mut expanded = 0usize;
    let mut fixed = true;
    for component in components {
        let additional = match component {
            TrackComponent::Single(track) => {
                fixed &= track.fixed();
                1
            }
            TrackComponent::Repeat { count, tracks } => {
                if tracks.is_empty() {
                    return false;
                }
                fixed &= tracks.iter().all(|track| track.fixed());
                let count = match count {
                    TrackRepeat::Count(0) => return false,
                    TrackRepeat::Count(count) => usize::from(*count),
                    TrackRepeat::AutoFill | TrackRepeat::AutoFit => {
                        auto_repeats += 1;
                        1
                    }
                };
                let Some(count) = count.checked_mul(tracks.len()) else {
                    return false;
                };
                count
            }
            TrackComponent::LineNames(names) => {
                if names.is_empty() {
                    return false;
                }
                0
            }
        };
        let Some(total) = expanded.checked_add(additional) else {
            return false;
        };
        expanded = total;
        if expanded > MAX_GRID_TRACKS {
            return false;
        }
    }
    auto_repeats == 0 || (auto_repeats == 1 && fixed)
}
