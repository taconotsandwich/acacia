use super::*;

#[test]
fn edge_shape_needs_two_finite_points() {
    assert_eq!(EDGE_MIN_POINTS, 2);
    assert!(!is_valid_edge(&[]));
    assert!(!is_valid_edge(&[Vector2::ZERO]));
    assert!(is_valid_edge(&[Vector2::ZERO, Vector2::UNIT_X]));
    assert!(is_valid_edge(&[Vector2::ZERO, Vector2::UNIT_X, Vector2::ONE]));
    assert!(!is_valid_edge(&[Vector2::ZERO, Vector2::new(f32::NAN, 0.0)]));
    assert!(!is_valid_edge(&[
        Vector2::ZERO,
        Vector2::UNIT_X,
        Vector2::new(0.0, f32::INFINITY)
    ]));
}

mod gravity {
    use super::*;
    use crate::test_support::{Queries, recording_worlds};

    const DEFAULT_GRAVITY: Vector2 = Vector2::new(0.0, -4.0);
    const SETTINGS_GRAVITY: Vector2 = Vector2::new(1.0, -7.5);
    const OTHER: WorldId2D = WorldId2D(3);

    fn worlds() -> PhysicsWorlds2D {
        recording_worlds(&Queries::default(), DEFAULT_GRAVITY)
    }

    fn settings() -> PhysicsSettings2D {
        PhysicsSettings2D {
            gravity: SETTINGS_GRAVITY,
            ..PhysicsSettings2D::default()
        }
    }

    #[test]
    fn a_world_answers_its_own_gravity_over_the_settings() {
        let mut worlds = worlds();
        worlds.get_or_default(WorldId2D::default()).gravity = Vector2::new(0.0, -2.0);
        worlds.get_or_default(OTHER).gravity = Vector2::new(3.0, 0.0);
        let settings = settings();
        assert_eq!(
            gravity_2d(Some(&worlds), Some(&settings), WorldId2D::default()),
            Some(Vector2::new(0.0, -2.0))
        );
        assert_eq!(
            gravity_2d(Some(&worlds), Some(&settings), OTHER),
            Some(Vector2::new(3.0, 0.0))
        );
    }

    #[test]
    fn the_default_world_answers_the_settings_gravity_until_it_exists() {
        let worlds = worlds();
        let settings = settings();
        assert_eq!(
            gravity_2d(Some(&worlds), Some(&settings), WorldId2D::default()),
            Some(SETTINGS_GRAVITY)
        );
        assert_eq!(
            gravity_2d(None, Some(&settings), WorldId2D::default()),
            Some(SETTINGS_GRAVITY)
        );
        assert_eq!(gravity_2d(Some(&worlds), None, WorldId2D::default()), None);
    }

    #[test]
    fn another_world_has_no_gravity_until_it_exists() {
        let worlds = worlds();
        let settings = settings();
        assert_eq!(gravity_2d(Some(&worlds), Some(&settings), OTHER), None);
        assert_eq!(gravity_2d(None, Some(&settings), OTHER), None);
    }

    #[test]
    fn setting_the_default_world_gravity_creates_it_and_seeds_later_worlds() {
        let mut worlds = worlds();
        apply_set_gravity_2d(&mut worlds, WorldId2D::default(), Vector2::new(0.5, -1.5));
        assert_eq!(
            worlds.get(WorldId2D::default()).map(|world| world.gravity),
            Some(Vector2::new(0.5, -1.5))
        );
        assert_eq!(worlds.default_gravity, Vector2::new(0.5, -1.5));
        assert_eq!(worlds.get_or_default(OTHER).gravity, Vector2::new(0.5, -1.5));
    }

    #[test]
    fn setting_another_world_gravity_creates_it_and_leaves_the_default() {
        let mut worlds = worlds();
        apply_set_gravity_2d(&mut worlds, OTHER, Vector2::new(2.0, 1.0));
        assert_eq!(
            worlds.get(OTHER).map(|world| world.gravity),
            Some(Vector2::new(2.0, 1.0))
        );
        assert_eq!(worlds.default_gravity, DEFAULT_GRAVITY);
        assert!(!worlds.contains(WorldId2D::default()));
    }

    #[test]
    fn setting_an_existing_world_gravity_overwrites_it() {
        let mut worlds = worlds();
        worlds.get_or_default(OTHER).gravity = Vector2::new(9.0, 9.0);
        apply_set_gravity_2d(&mut worlds, OTHER, Vector2::new(-1.0, 0.0));
        assert_eq!(
            worlds.get(OTHER).map(|world| world.gravity),
            Some(Vector2::new(-1.0, 0.0))
        );
    }

    #[test]
    fn only_the_default_world_gravity_reaches_the_settings() {
        let mut settings = settings();
        apply_set_settings_gravity_2d(&mut settings, OTHER, Vector2::new(2.0, 1.0));
        assert_eq!(settings.gravity, SETTINGS_GRAVITY);
        apply_set_settings_gravity_2d(&mut settings, WorldId2D::default(), Vector2::new(0.5, -1.5));
        assert_eq!(settings.gravity, Vector2::new(0.5, -1.5));
    }
}
