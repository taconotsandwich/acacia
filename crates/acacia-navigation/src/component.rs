//! What the 2D and 3D agent and obstacle components refuse, and the checks
//! their setters share.

/// The lowest avoidance priority an agent can have; 0 is the highest.
pub const MAX_AVOIDANCE_PRIORITY: u8 = 99;

/// Why a `NavMeshAgent2D` or `NavMeshAgent3D` setter or call was refused.
#[derive(Debug, Clone, Copy, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum NavAgentError {
    #[error("speed must be finite and non-negative, got {0}")]
    InvalidSpeed(f32),
    #[error("angular_speed must be finite and non-negative, got {0}")]
    InvalidAngularSpeed(f32),
    #[error("acceleration must be finite and non-negative, got {0}")]
    InvalidAcceleration(f32),
    #[error("stopping_distance must be finite and non-negative, got {0}")]
    InvalidStoppingDistance(f32),
    #[error("radius must be finite and non-negative, got {0}")]
    InvalidRadius(f32),
    #[error("avoidance_priority must be 0 to {MAX_AVOIDANCE_PRIORITY}, got {0}")]
    InvalidAvoidancePriority(u8),
    /// The named value has a component that is NaN or infinite.
    #[error("{0} must contain only finite values")]
    NotFinite(&'static str),
    /// The node is dead or has no agent.
    #[error("the node is dead or has no navmesh agent")]
    MissingAgent,
    /// The world is drawing the node, so no call can move it now.
    #[error("the node cannot move while the world is being drawn")]
    WorldInUse,
}

/// Why a `NavMeshObstacle2D` or `NavMeshObstacle3D` setter or script call was
/// refused.
#[derive(Debug, Clone, Copy, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum NavObstacleError {
    /// The named field of the shape is out of its range.
    #[error("the obstacle shape is refused: {0} must be finite and positive")]
    InvalidShape(&'static str),
    #[error("carve_move_threshold must be finite and non-negative, got {0}")]
    InvalidCarveMoveThreshold(f32),
    /// The node is dead or has no obstacle.
    #[error("the node is dead or has no navmesh obstacle")]
    MissingObstacle,
}

/// `value` when it is finite and not negative.
pub fn non_negative<E>(value: f32, refuse: impl FnOnce(f32) -> E) -> Result<f32, E> {
    if value.is_finite() && value >= 0.0 {
        Ok(value)
    } else {
        Err(refuse(value))
    }
}

/// `value` when every agent can have it as its avoidance priority.
pub fn avoidance_priority(value: u8) -> Result<u8, NavAgentError> {
    if value > MAX_AVOIDANCE_PRIORITY {
        return Err(NavAgentError::InvalidAvoidancePriority(value));
    }
    Ok(value)
}

/// Whether each of an obstacle shape's `dimensions`, named `field`, is finite
/// and positive.
pub fn positive_shape(field: &'static str, dimensions: &[f32]) -> Result<(), NavObstacleError> {
    if dimensions.iter().all(|value| value.is_finite() && *value > 0.0) {
        Ok(())
    } else {
        Err(NavObstacleError::InvalidShape(field))
    }
}

#[cfg(test)]
#[path = "tests/component/mod.rs"]
mod tests;
