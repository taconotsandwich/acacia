use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::*;

/// The samples C# replays too (`NoiseTests` in `dotnet/Acacia/Engine/Tests`).
fn shared_values() -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/mathematics/noise.tsv");
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

fn sample(function: &str, point: &[f32], octaves: u32, seed: u32) -> String {
    let value = match function {
        "value_2d" => Noise::value_2d(Vector2::new(point[0], point[1]), seed),
        "value_3d" => Noise::value_3d(Vector3::new(point[0], point[1], point[2]), seed),
        "fbm_2d" => Noise::fbm_2d(Vector2::new(point[0], point[1]), octaves, seed),
        "fbm_3d" => Noise::fbm_3d(Vector3::new(point[0], point[1], point[2]), octaves, seed),
        other => panic!("unknown function `{other}` in noise.tsv"),
    };
    format!("{:08x}", value.to_bits())
}

#[test]
fn samples_match_the_pinned_values_shared_with_csharp() {
    let pinned = shared_values();
    let mut checked = 0;
    for line in pinned.lines().filter(|line| !line.is_empty() && !line.starts_with('#')) {
        let columns: Vec<&str> = line.split('\t').collect();
        let point: Vec<f32> = columns[1].split(',').map(|part| part.parse().unwrap()).collect();
        let octaves = columns[2].parse().unwrap();
        let seed = u32::from_str_radix(columns[3], 16).unwrap();
        assert_eq!(sample(columns[0], &point, octaves, seed), columns[4], "sample {line}");
        checked += 1;
    }
    assert!(checked > 0);
}

#[test]
fn values_stay_in_the_signed_unit_range() {
    for step in 0..2000 {
        let t = step as f32 * 0.173 - 150.0;
        for value in [
            Noise::value_2d(Vector2::new(t, -0.7 * t), 3),
            Noise::value_3d(Vector3::new(t, 0.3 * t, -t), 3),
            Noise::fbm_2d(Vector2::new(-t, t), 5, 9),
            Noise::fbm_3d(Vector3::new(t, t, 0.5 * t), 5, 9),
        ] {
            assert!((-1.0..1.0).contains(&value), "{value}");
        }
    }
}

#[test]
fn lattice_points_take_their_hashed_value_and_the_field_is_continuous() {
    let at = Noise::value_2d(Vector2::new(3.0, -2.0), 0);
    let near = Noise::value_2d(Vector2::new(3.0 + 1e-4, -2.0 - 1e-4), 0);
    assert!((at - near).abs() < 1e-3);
    assert_eq!(at, lattice_2d(3, -2, 0));
    assert_eq!(
        Noise::value_3d(Vector3::new(-1.0, 4.0, 2.0), 5),
        lattice_3d(-1, 4, 2, 5)
    );
}

#[test]
fn seeds_give_different_fields() {
    let point = Vector3::new(0.37, 1.91, -2.4);
    assert_ne!(Noise::value_3d(point, 0), Noise::value_3d(point, 1));
    assert_ne!(
        Noise::fbm_2d(point.as_vector2(), 4, 0),
        Noise::fbm_2d(point.as_vector2(), 4, 1)
    );
}

#[test]
fn fbm_clamps_its_octave_count() {
    let point = Vector2::new(0.6, 0.2);
    assert_eq!(Noise::fbm_2d(point, 0, 2), Noise::fbm_2d(point, 1, 2));
    assert_eq!(Noise::fbm_2d(point, 1, 2), Noise::value_2d(point, 2));
    assert_eq!(
        Noise::fbm_3d(Vector3::from_xy(point, 1.5), 40, 2),
        Noise::fbm_3d(Vector3::from_xy(point, 1.5), 8, 2)
    );
    assert_ne!(
        Noise::fbm_3d(Vector3::from_xy(point, 1.5), 7, 2),
        Noise::fbm_3d(Vector3::from_xy(point, 1.5), 8, 2)
    );
}

#[test]
fn coordinates_at_the_integer_limits_wrap_instead_of_overflowing() {
    let value = Noise::value_2d(Vector2::new(3.0e9, -3.0e9), 0);
    assert!(value.is_finite());
    let value = Noise::value_3d(Vector3::splat(3.0e9), 0);
    assert!(value.is_finite());
}
