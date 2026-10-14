use super::*;

#[test]
fn hash_matches_the_wgsl_finalizer() {
    // Reference values computed from the WGSL `hash_u32` arithmetic.
    assert_eq!(hash_u32(0), 0);
    assert_eq!(hash_u32(1), 0x6889_90c0);
    assert_eq!(hash_u32(2), 0xd113_2181);
    assert_eq!(hash_u32(0x1234), 0xd861_4160);
    assert_eq!(hash_u32(0xdead_beef), 0xe628_c683);
}

#[test]
fn rand_unit_stays_in_the_half_open_unit_interval() {
    assert_eq!(rand_unit(0), 0.0);
    assert!(rand_unit(u32::MAX) < 1.0);
    for x in [1u32, 255, 256, 0x8000_0000, 0xffff_ff00] {
        let value = rand_unit(x);
        assert!((0.0..1.0).contains(&value), "{x:#x} -> {value}");
    }
}

#[test]
fn particle_seeds_are_distinct_and_replayable() {
    let seed = fold_seed(0x1234_5678_9abc_def0);
    let seeds: Vec<u32> = (0..256).map(|i| particle_seed(seed, i)).collect();
    let mut unique = seeds.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(
        unique.len(),
        seeds.len(),
        "every spawn index gets its own seed"
    );
    assert_eq!(seeds[17], particle_seed(seed, 17), "same inputs, same seed");
}

#[test]
fn channels_are_independent_draws() {
    let random = ParticleRandom::new(particle_seed(7, 3));
    assert_ne!(random.unit(channel::SPEED), random.unit(channel::LIFETIME));
    assert_ne!(
        random.unit(channel::modifier(0)),
        random.unit(channel::modifier(1))
    );
    // A draw is a pure function of seed and channel.
    assert_eq!(random.unit(channel::SIZE), random.unit(channel::SIZE));
}

#[test]
fn range_draws_respect_their_bounds_in_either_order() {
    for i in 0..64 {
        let random = ParticleRandom::new(particle_seed(99, i));
        let up = random.range(channel::SPEED, 2.0, 5.0);
        assert!((2.0..5.0).contains(&up));
        let down = random.range(channel::SPEED, 5.0, 2.0);
        assert!(down > 2.0 && down <= 5.0);
    }
}

#[test]
fn sphere_and_circle_draws_are_unit_length() {
    for i in 0..64 {
        let random = ParticleRandom::new(particle_seed(5, i));
        let sphere = random.unit_sphere(0x41, 0x42);
        assert!((sphere.length() - 1.0).abs() < 1.0e-4, "{sphere}");
        let circle = random.unit_circle(0x43);
        assert!((circle.length() - 1.0).abs() < 1.0e-4, "{circle}");
    }
}

#[test]
fn event_seeds_depend_on_key_and_counter() {
    let a = event_seed(11, channel::RATE, 0);
    assert_ne!(a, event_seed(11, channel::RATE, 1));
    assert_ne!(a, event_seed(11, channel::BURST, 0));
    assert_ne!(a, event_seed(12, channel::RATE, 0));
}
