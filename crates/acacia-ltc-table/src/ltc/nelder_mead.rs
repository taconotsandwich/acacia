//! Nelder-Mead downhill simplex with the standard coefficients (reflect 1,
//! expand 2, contract 0.5, shrink 0.5).

pub(super) struct Settings {
    /// Offset of each initial simplex vertex from the start along one axis.
    pub(super) delta: f64,
    /// Stop when the best and worst values agree to this relative tolerance.
    pub(super) tolerance: f64,
    pub(super) max_iterations: usize,
}

/// Returns the best point found and its value.
pub(super) fn minimize<const D: usize>(
    start: [f64; D],
    settings: &Settings,
    mut objective: impl FnMut(&[f64; D]) -> f64,
) -> ([f64; D], f64) {
    let mut points = vec![start; D + 1];
    for (axis, point) in points.iter_mut().skip(1).enumerate() {
        point[axis] += settings.delta;
    }
    let mut values: Vec<f64> = points.iter().map(&mut objective).collect();
    let mut order: Vec<usize> = (0..=D).collect();
    for _ in 0..settings.max_iterations {
        order.sort_by(|&a, &b| values[a].total_cmp(&values[b]));
        let (lowest, next_highest, highest) = (order[0], order[D - 1], order[D]);
        let low = values[lowest].abs();
        let high = values[highest].abs();
        if 2.0 * (low - high).abs() <= (low + high) * settings.tolerance {
            break;
        }

        let mut centroid = [0.0; D];
        for (index, point) in points.iter().enumerate() {
            if index != highest {
                for (sum, coordinate) in centroid.iter_mut().zip(point) {
                    *sum += coordinate;
                }
            }
        }
        for value in &mut centroid {
            *value /= D as f64;
        }
        let worst = points[highest];
        let toward = |t: f64| -> [f64; D] {
            std::array::from_fn(|axis| centroid[axis] + t * (centroid[axis] - worst[axis]))
        };

        let reflected = toward(1.0);
        let reflected_value = objective(&reflected);
        if reflected_value < values[next_highest] {
            let (mut point, mut value) = (reflected, reflected_value);
            if reflected_value < values[lowest] {
                let expanded = toward(2.0);
                let expanded_value = objective(&expanded);
                if expanded_value < reflected_value {
                    (point, value) = (expanded, expanded_value);
                }
            }
            points[highest] = point;
            values[highest] = value;
            continue;
        }

        let contracted = toward(-0.5);
        let contracted_value = objective(&contracted);
        if contracted_value < values[highest] {
            points[highest] = contracted;
            values[highest] = contracted_value;
            continue;
        }

        let best = points[lowest];
        for (index, (point, value)) in points.iter_mut().zip(&mut values).enumerate() {
            if index != lowest {
                let old = *point;
                *point = std::array::from_fn(|axis| best[axis] + 0.5 * (old[axis] - best[axis]));
                *value = objective(point);
            }
        }
    }
    let best = (0..=D)
        .min_by(|&a, &b| values[a].total_cmp(&values[b]))
        .unwrap_or(0);
    (points[best], values[best])
}
