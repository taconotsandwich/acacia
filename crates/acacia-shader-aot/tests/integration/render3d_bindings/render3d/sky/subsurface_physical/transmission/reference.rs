//! Independent normal-thickness slab reference; no destination albedo or exposure.
pub(super) fn tail(distance: f64, thickness: f64) -> f64 {
    assert!(distance.is_finite() && distance >= 0.0);
    assert!(thickness.is_finite() && thickness >= 0.0);
    if thickness == 0.0 {
        return 1.0;
    }
    if distance == 0.0 {
        return 0.0;
    }
    0.25 * (-thickness / distance).exp() + 0.75 * (-thickness / (3.0 * distance)).exp()
}

pub(super) fn interface(cosine: f64, ior: f64) -> f64 {
    assert!((0.0..=1.0).contains(&cosine));
    assert!((1.0..=2.0).contains(&ior));
    if ior == 1.0 {
        return 1.0;
    }
    if cosine == 0.0 {
        return 0.0;
    }
    let refracted = (1.0 - (1.0 - cosine * cosine) / (ior * ior)).sqrt();
    let s = (cosine - ior * refracted) / (cosine + ior * refracted);
    let p = (ior * cosine - refracted) / (ior * cosine + refracted);
    1.0 - 0.5 * (s * s + p * p)
}

pub(super) fn throughput(
    distances: [f64; 3],
    thickness: f64,
    tint: [f64; 3],
    ior: f64,
    entry_cosine: f64,
    exit_cosine: f64,
) -> [f64; 3] {
    let boundaries = interface(entry_cosine, ior) * interface(exit_cosine, ior);
    std::array::from_fn(|c| {
        assert!((0.0..=1.0).contains(&tint[c]));
        tint[c] * boundaries * tail(distances[c], thickness)
    })
}

#[test]
fn thin_slab_reference_preserves_units_and_interfaces() {
    // Integrate 2*pi*r*K(sqrt(r*r+t*t)) dr using s=sqrt(r*r+t*t).
    // The numerical density integral does not use the analytic antiderivative.
    let numerical = |distance: f64, thickness: f64| {
        let steps = 8192;
        let h = 120.0 * distance / f64::from(steps);
        let density =
            |s: f64| ((-s / distance).exp() + (-s / (3.0 * distance)).exp()) / (4.0 * distance);
        let mut total = density(thickness) + density(thickness + 120.0 * distance);
        for i in 1..steps {
            total +=
                f64::from(if i % 2 == 0 { 2 } else { 4 }) * density(thickness + f64::from(i) * h);
        }
        total * h / 3.0
    };
    for distance in [0.000001, 0.02, 2.0] {
        let mut previous = 1.0;
        for ratio in [0.0, 0.125, 1.0, 4.0, 16.0] {
            let t = ratio * distance;
            let analytic = tail(distance, t);
            assert!((analytic - numerical(distance, t)).abs() < 5e-9);
            assert!((analytic - tail(distance * 100.0, t * 100.0)).abs() < 1e-14);
            assert!(analytic <= previous);
            previous = analytic;
        }
    }
    assert_eq!(tail(0.0, 0.0), 1.0);
    assert_eq!(tail(0.0, 0.001), 0.0);
    assert_eq!(interface(0.0, 1.0), 1.0);
    assert_eq!(interface(0.0, 1.5), 0.0);
    assert!((interface(1.0, 1.5) - 0.96).abs() < 1e-14);
    assert_eq!(throughput([0.0; 3], 0.0, [1.0; 3], 1.0, 1.0, 1.0), [1.0; 3]);
    assert_eq!(
        throughput([0.01; 3], 0.01, [0.0; 3], 1.5, 1.0, 1.0),
        [0.0; 3]
    );
    let tint = [0.8, 0.5, 0.25];
    let value = throughput([0.05, 0.02, 0.0075], 0.0125, tint, 1.4, 1.0, 1.0);
    assert!(value[0] > value[1] && value[1] > value[2] && value[2] > 0.0);
    for c in 0..3 {
        assert!(value[c] < tint[c]);
    }
    eprintln!(
        "thin slab independent numerical15, unit15, endpoint/interface controls; throughput={value:?}"
    );
}
