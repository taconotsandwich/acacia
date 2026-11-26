//! Schedule set names shared by the navigation runtimes, and the error they
//! report while installing.

pub const NAV_CONFIG_INIT_SET: &str = "NavConfigInit";
pub const NAV_OBSTACLE_CARVE_SET: &str = "NavObstacleCarve";
pub const NAV_AGENT_UPDATE_SET: &str = "NavAgentUpdate";
pub const NAV_RVO_STEP_SET: &str = "NavRvoStep";
pub const NAV_DEBUG_DRAW_SET: &str = "NavDebugDraw";

/// Errors reported while installing dimension-owned navigation descriptors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NavigationPluginError {
    #[error(
        "NodeComponentRegistry is unavailable while installing navigation component serialization"
    )]
    MissingNodeComponentRegistry,
}
