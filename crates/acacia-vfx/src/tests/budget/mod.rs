use super::*;

#[test]
fn default_budget_is_spec_values() {
    let b = VfxBudget::default();
    assert_eq!(b.global_particle_budget, 100_000);
    assert_eq!(b.cpu_budget_bytes, 32 * 1024 * 1024);
    assert_eq!(b.frame_remaining(), 100_000);
}

#[test]
fn begin_frame_refills_remaining() {
    let mut b = VfxBudget::with_global_budget(100);
    b.reserve(40);
    assert_eq!(b.frame_remaining(), 60);
    b.begin_frame();
    assert_eq!(b.frame_remaining(), 100);
}

#[test]
fn reserve_clamps_to_remaining() {
    let mut b = VfxBudget::with_global_budget(10);
    assert_eq!(b.reserve(4), 4);
    assert_eq!(b.frame_remaining(), 6);
    // Asking for more than remains grants only what is left.
    assert_eq!(b.reserve(100), 6);
    assert_eq!(b.frame_remaining(), 0);
    // Exhausted: further requests grant nothing.
    assert_eq!(b.reserve(1), 0);
}

#[test]
fn account_subtracts_existing_without_spawning() {
    let mut b = VfxBudget::with_global_budget(100);
    b.account(30);
    assert_eq!(b.frame_remaining(), 70);
    // Over-accounting saturates at zero rather than underflowing.
    b.account(1000);
    assert_eq!(b.frame_remaining(), 0);
}

#[test]
fn culling_config_default_simulates_off_screen() {
    assert!(CullingConfig::default().simulate_off_screen);
}

#[test]
fn should_simulate_visible_always_true() {
    let on = CullingConfig {
        simulate_off_screen: true,
    };
    let off = CullingConfig {
        simulate_off_screen: false,
    };
    assert!(should_simulate_while_culled(true, &on));
    assert!(should_simulate_while_culled(true, &off));
}

#[test]
fn should_simulate_culled_respects_toggle() {
    let on = CullingConfig {
        simulate_off_screen: true,
    };
    let off = CullingConfig {
        simulate_off_screen: false,
    };
    // Culled + simulate_off_screen => keep simulating.
    assert!(should_simulate_while_culled(false, &on));
    // Culled + paused => freeze.
    assert!(!should_simulate_while_culled(false, &off));
}

#[test]
fn culling_config_round_trips() {
    let cfg = CullingConfig {
        simulate_off_screen: false,
    };
    let toml = toml::to_string(&cfg).expect("serialize");
    let parsed: CullingConfig = toml::from_str(&toml).expect("deserialize");
    assert_eq!(parsed, cfg);
}
