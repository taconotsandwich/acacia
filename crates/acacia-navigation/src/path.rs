//! Computed navigation path compatibility surface.

pub use acacia_navigation_core::path::NavPath3D;

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;

    #[test]
    fn empty_path_is_empty() {
        let path = NavPath3D::empty();
        assert!(path.is_empty());
    }

    #[test]
    fn empty_path_has_no_waypoints() {
        let path = NavPath3D::empty();
        assert!(path.waypoints().is_empty());
    }

    #[test]
    fn empty_path_total_length_zero() {
        let path = NavPath3D::empty();
        assert!((path.total_length() - 0.0).abs() < f32::EPSILON);
    }

    #[test]
    fn empty_path_is_not_complete() {
        let path = NavPath3D::empty();
        assert!(!path.is_complete());
    }

    #[test]
    fn from_waypoints_computes_total_length() {
        let points = vec![
            Vec3::ZERO,
            Vec3::new(3.0, 0.0, 0.0),
            Vec3::new(3.0, 0.0, 4.0),
        ];
        let path = NavPath3D::from_waypoints(points.clone(), points[2]);
        assert!((path.total_length() - 7.0).abs() < 1e-5);
    }

    #[test]
    fn from_waypoints_is_complete_when_last_matches_goal() {
        let points = vec![Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0)];
        let path = NavPath3D::from_waypoints(points.clone(), points[1]);
        assert!(path.is_complete());
    }

    #[test]
    fn from_waypoints_is_incomplete_when_last_misses_goal() {
        let points = vec![Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0)];
        let path = NavPath3D::from_waypoints(points, Vec3::new(5.0, 0.0, 5.0));
        assert!(!path.is_complete());
    }
}
