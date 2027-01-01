use crate::engine::ToGlam;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::*;

/// The draws C# replays too (`RandomTests` in `dotnet/Acacia/Engine/Tests`).
fn shared_values() -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/mathematics/random.tsv");
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

fn bits(values: &[f32]) -> String {
    values
        .iter()
        .map(|value| format!("{:08x}", value.to_bits()))
        .collect::<Vec<_>>()
        .join(",")
}

fn draw(random: &mut SeededRandom, name: &str, arguments: &str) -> String {
    let numbers: Vec<&str> = arguments.split(',').filter(|part| !part.is_empty()).collect();
    match name {
        "next_u64" => format!("{:016x}", random.next_u64()),
        "next_u32" => format!("{:08x}", random.next_u32()),
        "value" => bits(&[random.value()]),
        "range" => bits(&[random.range(numbers[0].parse().unwrap(), numbers[1].parse().unwrap())]),
        "range_int" => format!(
            "{}",
            random.range_int(numbers[0].parse().unwrap(), numbers[1].parse().unwrap())
        ),
        "inside_unit_circle" => bits(&random.inside_unit_circle().to_array()),
        "on_unit_circle" => bits(&random.on_unit_circle().to_array()),
        "inside_unit_sphere" => bits(&random.inside_unit_sphere().to_array()),
        "on_unit_sphere" => bits(&random.on_unit_sphere().to_array()),
        "rotation" => bits(&random.rotation().to_array()),
        "state" => format!("{:016x}", random.state()),
        other => panic!("unknown draw `{other}` in random.tsv"),
    }
}

#[test]
fn draws_match_the_pinned_sequence_shared_with_csharp() {
    let pinned = shared_values();
    let mut random = None;
    let mut checked = 0;
    for line in pinned.lines().filter(|line| !line.is_empty() && !line.starts_with('#')) {
        let columns: Vec<&str> = line.split('\t').collect();
        if columns[0] == "seed" {
            random = Some(SeededRandom::new(u64::from_str_radix(columns[1], 16).unwrap()));
            continue;
        }
        let random = random.as_mut().expect("a seed line comes first");
        assert_eq!(draw(random, columns[0], columns[1]), columns[2], "draw {line}");
        checked += 1;
    }
    assert!(checked > 0);
}

#[test]
fn next_u64_is_the_split_mix64_stream() {
    let mut random = SeededRandom::new(0);
    assert_eq!(random.next_u64(), 0xe220_a839_7b1d_cdaf);
    assert_eq!(random.next_u64(), 0x6e78_9e6a_a1b9_65f4);
    assert_eq!(random.state(), SPLITMIX64_GAMMA.wrapping_mul(2));
}

#[test]
fn set_state_repeats_the_sequence() {
    let mut random = SeededRandom::new(42);
    random.next_u64();
    let state = random.state();
    let expected = [random.next_u64(), random.next_u64()];
    random.set_state(state);
    assert_eq!([random.next_u64(), random.next_u64()], expected);
}

#[test]
fn value_and_range_stay_in_their_half_open_ranges() {
    let mut random = SeededRandom::new(7);
    for _ in 0..1000 {
        let value = random.value();
        assert!((0.0..1.0).contains(&value));
        let ranged = random.range(-2.0, 3.0);
        assert!((-2.0..3.0).contains(&ranged));
        let int = random.range_int(-3, 4);
        assert!((-3..4).contains(&int));
    }
}

#[test]
fn range_int_reaches_both_ends_and_handles_empty_and_full_spans() {
    let mut random = SeededRandom::new(1);
    let mut seen = [false; 3];
    for _ in 0..200 {
        seen[(random.range_int(5, 8) - 5) as usize] = true;
    }
    assert_eq!(seen, [true; 3]);
    assert_eq!(random.range_int(4, 4), 4);
    assert_eq!(random.range_int(9, 2), 9);
    let wide = random.range_int(i32::MIN, i32::MAX);
    assert!(wide < i32::MAX);
}

#[test]
fn circle_sphere_and_rotation_draws_respect_their_lengths() {
    let mut random = SeededRandom::new(99);
    for _ in 0..200 {
        assert!(random.inside_unit_circle().length() <= 1.0);
        assert!((random.on_unit_circle().length() - 1.0).abs() < 1e-6);
        assert!(random.inside_unit_sphere().length() <= 1.0);
        assert!((random.on_unit_sphere().length() - 1.0).abs() < 1e-6);
        assert!(random.rotation().to_glam().is_normalized());
    }
}
