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
    assert!(EventConfig {
        death: true,
        ..Default::default()
    }
    .any());
    assert!(EventConfig {
        collision: true,
        ..Default::default()
    }
    .any());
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

#[test]
fn death_event_holds_final_state() {
    let e = ParticleDeathEvent {
        position: Vec3::new(1.0, 2.0, 3.0),
        velocity: Vec3::new(0.0, -1.0, 0.0),
        lifetime: 2.5,
    };
    assert_eq!(e.position, Vec3::new(1.0, 2.0, 3.0));
    assert_eq!(e.lifetime, 2.5);
}

#[test]
fn collision_event_optional_entity() {
    let hit = ParticleCollisionEvent {
        position: Vec3::ZERO,
        normal: Vec3::Y,
        collided: Some(Entity::new(7, 1)),
    };
    assert_eq!(hit.collided, Some(Entity::new(7, 1)));
    let miss_entity = ParticleCollisionEvent {
        position: Vec3::ZERO,
        normal: Vec3::Y,
        collided: None,
    };
    assert!(miss_entity.collided.is_none());
}
