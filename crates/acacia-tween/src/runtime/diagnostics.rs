use crate::{TweenClock, TweenError, TweenUpdatePhase};
use acacia_ecs::World;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TweenAdvanceDiagnostic {
    pub clock: TweenClock,
    pub phase: TweenUpdatePhase,
    pub last_error: Option<TweenError>,
    pub consecutive_rejections: u64,
    pub discarded_time: f64,
}

pub(super) fn empty() -> [TweenAdvanceDiagnostic; 8] {
    std::array::from_fn(|index| TweenAdvanceDiagnostic {
        clock: if index % 2 == 0 {
            TweenClock::Scaled
        } else {
            TweenClock::Unscaled
        },
        phase: [
            TweenUpdatePhase::Update,
            TweenUpdatePhase::FixedUpdate,
            TweenUpdatePhase::LateUpdate,
            TweenUpdatePhase::EarlyUpdate,
        ][index / 2],
        ..Default::default()
    })
}

impl TweenAdvanceDiagnostic {
    pub(super) fn record(&mut self, error: Option<TweenError>, delta: f64) -> bool {
        let report =
            error.is_some() && (self.consecutive_rejections == 0 || self.last_error != error);
        if let Some(error) = error {
            self.last_error = Some(error);
            self.consecutive_rejections = self.consecutive_rejections.saturating_add(1);
            if delta.is_finite() && delta > 0. {
                self.discarded_time = (self.discarded_time + delta).min(f64::MAX);
            }
        } else {
            self.consecutive_rejections = 0;
        }
        report
    }
}

pub(crate) fn copy(world: &World, destination: &mut [TweenAdvanceDiagnostic]) -> usize {
    let values = world
        .get_resource::<super::TweenRuntime>()
        .map_or_else(empty, |runtime| runtime.scheduled_diagnostics);
    let count = destination.len().min(values.len());
    destination[..count].copy_from_slice(&values[..count]);
    count
}
