//! Offline navmesh baking pipeline (voxelize -> regions -> contours -> mesh
//! -> detail). Foundation provides only the public API surface and stub
//! implementations; the baking fan-out branch fills in the Recast-style
//! algorithm.

pub(crate) mod contour;
pub(crate) mod detail;
pub(crate) mod mesh;
pub(crate) mod region;
pub(crate) mod voxelize;

use glam::{Quat, Vec3};
use thiserror::Error;

use crate::agent_type::AgentType;
use crate::navmesh::NavMesh;
use crate::obstacle::ObstacleShape;
use crate::off_mesh_link::OffMeshLink;

/// Input surface geometry for baking. Triangles defined by `vertices` /
/// `indices`. Optional area override applies a non-default area type to the
/// resulting polygons.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BakeSurface {
    /// Triangle vertices.
    pub vertices: Vec<Vec3>,
    /// Triangle indices (3 per triangle).
    pub indices: Vec<u32>,
    /// Override area type. `None` = default Walkable.
    pub area_override: Option<u8>,
}

/// Input obstacle volume for baking. Carves the heightfield before region
/// building.
#[derive(Clone, Debug, PartialEq)]
pub struct BakeObstacle {
    /// Obstacle shape.
    pub shape: ObstacleShape,
    /// World-space transform (position, rotation).
    pub transform: (Vec3, Quat),
}

/// Bake-time parameters controlling voxelization granularity, region size,
/// and detail mesh accuracy. Defaults follow the Recast reference values.
#[derive(Clone, Debug, PartialEq)]
pub struct NavMeshBakeSettings {
    /// Voxel cell size (horizontal). Smaller = more accurate, slower bake.
    pub cell_size: f32,
    /// Voxel cell height (vertical).
    pub cell_height: f32,
    /// Minimum region area in voxel cells. Regions smaller than this are removed.
    pub min_region_area: u32,
    /// Regions smaller than this are merged into larger neighbors.
    pub merge_region_area: u32,
    /// Maximum edge length in the polygon mesh (world units).
    pub max_edge_length: f32,
    /// Maximum distance the simplified contour may deviate from the raw contour.
    pub max_simplification_error: f32,
    /// Maximum number of vertices per polygon (3-6).
    pub max_verts_per_poly: u8,
    /// Detail mesh sampling distance.
    pub detail_sample_distance: f32,
    /// Maximum error allowed in the detail mesh height.
    pub detail_sample_max_error: f32,
    /// Bake bounds (axis-aligned). `None` = auto-compute from input geometry.
    pub bounds: Option<(Vec3, Vec3)>,
}

impl Default for NavMeshBakeSettings {
    fn default() -> Self {
        Self {
            cell_size: 0.3,
            cell_height: 0.2,
            min_region_area: 8,
            merge_region_area: 20,
            max_edge_length: 12.0,
            max_simplification_error: 1.3,
            max_verts_per_poly: 6,
            detail_sample_distance: 6.0,
            detail_sample_max_error: 1.0,
            bounds: None,
        }
    }
}

/// Errors produced by the baking pipeline.
#[derive(Debug, Error)]
pub enum BakeError {
    /// No input geometry was provided.
    #[error("no input geometry to bake")]
    NoGeometry,
    /// Input contained degenerate triangles or vertices.
    #[error("degenerate input geometry: {0}")]
    DegenerateInput(String),
    /// Generic catch-all for internal failures.
    #[error("internal bake error: {0}")]
    InternalError(String),
}

/// Handle returned by [`NavMeshBuilder::bake_async`]. Polled for completion.
///
/// Foundation provides an immediately-ready stub; the baking branch will
/// replace the inner representation with a JoinHandle.
pub struct BakeHandle {
    state: BakeHandleState,
}

#[allow(dead_code)] // Pending variant constructed by the baking branch
enum BakeHandleState {
    Ready(Option<Result<NavMesh, BakeError>>),
    Pending,
}

impl BakeHandle {
    /// Construct a handle whose result is immediately available.
    pub(crate) fn ready(result: Result<NavMesh, BakeError>) -> Self {
        Self {
            state: BakeHandleState::Ready(Some(result)),
        }
    }

    /// Construct a handle whose result is still pending. Reserved for the
    /// baking branch.
    #[allow(dead_code)] // constructed by the baking branch
    pub(crate) fn pending() -> Self {
        Self {
            state: BakeHandleState::Pending,
        }
    }

    /// Whether the result is ready to be taken.
    pub fn is_complete(&self) -> bool {
        matches!(self.state, BakeHandleState::Ready(Some(_)))
    }

    /// Take the result if it is ready. Returns `None` while the handle is
    /// still pending or has already been consumed.
    pub fn try_take(&mut self) -> Option<Result<NavMesh, BakeError>> {
        match &mut self.state {
            BakeHandleState::Ready(slot) => slot.take(),
            BakeHandleState::Pending => None,
        }
    }
}

/// Collects scene geometry and bake settings, produces a [`NavMesh`].
#[derive(Clone, Debug, Default)]
pub struct NavMeshBuilder {
    pub(crate) surfaces: Vec<BakeSurface>,
    pub(crate) obstacles: Vec<BakeObstacle>,
    pub(crate) off_mesh_links: Vec<OffMeshLink>,
}

impl NavMeshBuilder {
    /// Construct an empty builder.
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a surface (walkable geometry) to the bake input.
    pub fn add_surface(&mut self, surface: BakeSurface) {
        self.surfaces.push(surface);
    }

    /// Add an obstacle to the bake input.
    pub fn add_obstacle(&mut self, obstacle: BakeObstacle) {
        self.obstacles.push(obstacle);
    }

    /// Add an off-mesh link to the bake input.
    pub fn add_off_mesh_link(&mut self, link: OffMeshLink) {
        self.off_mesh_links.push(link);
    }

    /// Synchronous bake. Blocks the calling thread.
    ///
    /// Foundation stub: returns [`BakeError::NoGeometry`] if no surfaces were
    /// added, otherwise [`BakeError::InternalError`]. The baking branch
    /// implements the real pipeline.
    pub fn bake(
        &self,
        _agent_type: &AgentType,
        _settings: &NavMeshBakeSettings,
    ) -> Result<NavMesh, BakeError> {
        if self.surfaces.is_empty() {
            return Err(BakeError::NoGeometry);
        }
        Err(BakeError::InternalError(
            "baking unimplemented in foundation branch".into(),
        ))
    }

    /// Async bake on a background thread.
    ///
    /// Foundation stub: runs the synchronous stub immediately and returns a
    /// ready handle.
    pub fn bake_async(&self, agent_type: &AgentType, settings: &NavMeshBakeSettings) -> BakeHandle {
        BakeHandle::ready(self.bake(agent_type, settings))
    }
}
