/// Legible time ticks, bounded to eleven positions even for very long clips.
pub fn ruler_ticks(duration: f32) -> Vec<f32> {
    if !duration.is_finite() || duration <= 0.0 {
        return vec![0.0];
    }
    const STEPS: [f64; 12] = [
        0.1, 0.25, 0.5, 1.0, 2.0, 5.0, 10.0, 30.0, 60.0, 120.0, 300.0, 600.0,
    ];
    let duration = f64::from(duration);
    let target = duration / 10.0;
    let mut step = STEPS
        .into_iter()
        .find(|step| *step >= target)
        .unwrap_or(600.0);
    while step < target {
        step *= 10.0;
    }
    let count = (duration / step).floor() as usize;
    (0..=count)
        .map(|index| (index as f64 * step) as f32)
        .collect()
}

#[cfg(test)]
#[path = "tests/ruler.rs"]
mod tests;
