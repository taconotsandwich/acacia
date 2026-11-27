use super::*;

#[test]
fn event_config_default_is_all_off() {
    let cfg = EventConfig::default();
    assert!(!cfg.death);
    assert!(!cfg.collision);
    assert!(!cfg.any());
}

#[test]
fn collision_config_default_is_response_off_on_every_layer() {
    let cfg = CollisionConfig::default();
    assert!(!cfg.response);
    assert_eq!(cfg.bounce, 1.0);
    assert_eq!(cfg.dampen, 0.0);
    assert_eq!(cfg.lifetime_loss, 0.0);
    // A zero mask would match no collider, so an effect that enables
    // collisions without naming layers must still hit the world.
    assert_eq!(cfg.layers, u32::MAX);
}

#[test]
fn collision_config_round_trips() {
    let cfg = CollisionConfig {
        response: true,
        bounce: 0.25,
        dampen: 0.5,
        lifetime_loss: 0.75,
        layers: 0xF0F0,
        mode: CollisionMode::World,
    };
    let toml = toml::to_string(&cfg).expect("serialize");
    let parsed: CollisionConfig = toml::from_str(&toml).expect("deserialize");
    assert_eq!(parsed, cfg);
}

#[test]
fn collision_config_fills_defaults_for_omitted_fields() {
    // An authored block that names only the gate keeps every other knob at
    // its default (notably the all-layers mask).
    let parsed: CollisionConfig = toml::from_str("response = true").expect("deserialize");
    assert_eq!(
        parsed,
        CollisionConfig {
            response: true,
            ..Default::default()
        }
    );
}

#[test]
fn event_config_any_reports_enabled_events() {
    assert!(
        EventConfig {
            death: true,
            ..Default::default()
        }
        .any()
    );
    assert!(
        EventConfig {
            collision: true,
            ..Default::default()
        }
        .any()
    );
}

#[test]
fn event_config_round_trips() {
    let cfg = EventConfig {
        death: true,
        collision: true,
    };
    let toml = toml::to_string(&cfg).expect("serialize");
    let parsed: EventConfig = toml::from_str(&toml).expect("deserialize");
    assert_eq!(parsed, cfg);
}

#[test]
fn no_collisions_provider_never_hits() {
    let provider = NoCollisions;
    assert_eq!(
        provider.raycast(Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0), 0xFF),
        None
    );
}
