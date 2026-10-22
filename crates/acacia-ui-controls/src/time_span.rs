#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimeSpan {
    pub start: f64,
    pub duration: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimeSpanDrag {
    Move,
    TrimStart,
    TrimEnd,
}

/// Apply a time-axis drag from the original range, so repeated pointer updates
/// never accumulate rounding error. Trimming the start preserves the end.
pub fn drag_time_span(
    origin: TimeSpan,
    delta: f64,
    minimum_duration: f64,
    mode: TimeSpanDrag,
) -> Option<TimeSpan> {
    let end = origin.start + origin.duration;
    if !origin.start.is_finite()
        || !origin.duration.is_finite()
        || !end.is_finite()
        || origin.start < 0.0
        || origin.duration < 0.0
        || !delta.is_finite()
        || !minimum_duration.is_finite()
        || minimum_duration <= 0.0
    {
        return None;
    }
    let span = match mode {
        TimeSpanDrag::Move => TimeSpan {
            start: (origin.start + delta).max(0.0),
            ..origin
        },
        TimeSpanDrag::TrimStart => {
            let minimum = minimum_duration.min(origin.duration);
            let start = (origin.start + delta).clamp(0.0, end - minimum);
            TimeSpan {
                start,
                duration: end - start,
            }
        }
        TimeSpanDrag::TrimEnd => TimeSpan {
            duration: (origin.duration + delta).max(minimum_duration),
            ..origin
        },
    };
    (span.start.is_finite()
        && span.duration.is_finite()
        && (span.start + span.duration).is_finite())
    .then_some(span)
}

#[cfg(test)]
#[path = "tests/time_span.rs"]
mod tests;
