use alloc::string::String;
use alloc::vec::Vec;

use super::*;

/// The rows C# `AcaciaMath` checks too, so both languages give one answer.
fn shared_values() -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/mathematics/scalar_helpers.tsv");
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

fn numbers(column: &str) -> Vec<f32> {
    column.split(' ').map(|n| n.parse().unwrap()).collect()
}

fn evaluate(helper: &str, a: &[f32]) -> Vec<f32> {
    match helper {
        "lerp" => [lerp(a[0], a[1], a[2])].into(),
        "lerp_unclamped" => [lerp_unclamped(a[0], a[1], a[2])].into(),
        "move_towards" => [move_towards(a[0], a[1], a[2])].into(),
        "repeat" => [repeat(a[0], a[1])].into(),
        "inverse_lerp" => [inverse_lerp(a[0], a[1], a[2])].into(),
        "remap" => [remap(a[0], a[1], a[2], a[3], a[4])].into(),
        "smooth_step" => [smooth_step(a[0], a[1], a[2])].into(),
        "smooth_damp" => {
            let mut velocity = a[2];
            let result = smooth_damp(a[0], a[1], &mut velocity, a[3], a[4], a[5]);
            [result, velocity].into()
        }
        "delta_angle" => [delta_angle(a[0], a[1])].into(),
        "lerp_angle" => [lerp_angle(a[0], a[1], a[2])].into(),
        "move_towards_angle" => [move_towards_angle(a[0], a[1], a[2])].into(),
        "ping_pong" => [ping_pong(a[0], a[1])].into(),
        "approximately" => [if approximately(a[0], a[1]) { 1.0 } else { 0.0 }].into(),
        other => panic!("no scalar helper named {other}"),
    }
}

#[test]
fn every_shared_row_matches() {
    let shared = shared_values();
    let mut rows = 0;
    for line in shared.lines().filter(|line| !line.starts_with('#')) {
        let columns: Vec<&str> = line.split('\t').collect();
        let [helper, arguments, expected] = columns[..] else {
            panic!("row `{line}` needs three tab-separated columns");
        };
        let actual = evaluate(helper, &numbers(arguments));
        let expected = numbers(expected);
        assert_eq!(actual.len(), expected.len(), "{line}");
        for (actual, expected) in actual.iter().zip(&expected) {
            assert!(
                (actual - expected).abs() <= 1e-5 * expected.abs().max(1.0),
                "{line}: got {actual}"
            );
        }
        rows += 1;
    }
    assert_eq!(rows, 59);
}

#[test]
fn smooth_damp_settles_on_the_target_and_stops() {
    let mut value = 0.0;
    let mut velocity = 0.0;
    for _ in 0..200 {
        value = smooth_damp(value, 10.0, &mut velocity, 0.3, f32::INFINITY, 1.0 / 60.0);
        assert!(value <= 10.0);
    }
    assert!((value - 10.0).abs() < 1e-3);
    assert!(velocity.abs() < 1e-2);
}

#[test]
fn approximately_is_symmetric_and_scales_with_magnitude() {
    assert!(approximately(1.0e9, 1.0e9 + 512.0));
    assert!(approximately(1.0e9 + 512.0, 1.0e9));
    assert!(!approximately(1.0e9, 1.0e9 + 2048.0));
    assert!(!approximately(-1.0, 1.0));
}
