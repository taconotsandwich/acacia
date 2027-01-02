use super::*;
use acacia_core::engine::EntityBits;
use acacia_ecs::PhysicsLayerMask;

/// A filter whose fields besides the trigger mode are all set, so a test sees
/// that resolution passes them through.
fn filter(trigger_mode: QueryTriggerMode3D) -> PhysicsQueryFilter3D {
    PhysicsQueryFilter3D {
        layers: Some(PhysicsLayerMask::new(0b101)),
        trigger_mode,
        hit_backfaces: true,
        ignore: Some(Entity::new(7, 2)),
    }
}

fn settings(queries_hit_triggers: bool) -> PhysicsSettings3D {
    PhysicsSettings3D {
        queries_hit_triggers,
        ..PhysicsSettings3D::default()
    }
}

#[test]
fn use_global_collides_with_triggers_when_the_settings_hit_triggers() {
    assert_eq!(
        resolve_query_filter_3d(filter(QueryTriggerMode3D::UseGlobal), Some(&settings(true))),
        filter(QueryTriggerMode3D::Collide)
    );
}

#[test]
fn use_global_ignores_triggers_when_the_settings_do_not_hit_triggers() {
    assert_eq!(
        resolve_query_filter_3d(filter(QueryTriggerMode3D::UseGlobal), Some(&settings(false))),
        filter(QueryTriggerMode3D::Ignore)
    );
}

#[test]
fn use_global_collides_with_triggers_without_settings() {
    assert_eq!(
        resolve_query_filter_3d(filter(QueryTriggerMode3D::UseGlobal), None),
        filter(QueryTriggerMode3D::Collide)
    );
}

#[test]
fn an_explicit_trigger_mode_passes_through_whatever_the_settings() {
    let hit = settings(true);
    let skip = settings(false);
    for mode in [
        QueryTriggerMode3D::Ignore,
        QueryTriggerMode3D::Collide,
        QueryTriggerMode3D::Only,
    ] {
        for settings in [None, Some(&hit), Some(&skip)] {
            assert_eq!(
                resolve_query_filter_3d(filter(mode), settings),
                filter(mode),
                "{mode:?}"
            );
        }
    }
}
