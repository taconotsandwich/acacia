//! Bakes the triangle geometry an `Authoring.Navigation.Bake` request carries
//! into a navmesh in Play, for the play child of a project with either
//! navigation package.

use acacia_editor_play::{NavBakeParams, NavBakeReport, PlayError};
use acacia_editor_runtime::navmesh::NavMeshBaker;

const NAVIGATION_CORE: NavMeshBaker = bake;

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(NAVIGATION_CORE);
}

fn bake(
    vertices: &[f32],
    indices: &[u32],
    params: &NavBakeParams,
) -> Result<NavBakeReport, PlayError> {
    use acacia_navigation::agent_type::AgentType;
    use acacia_navigation3d::bake::{BakeSurface, NavMeshBakeSettings3D, NavMeshBuilder3D};
    use glam::Vec3;

    if vertices.is_empty() || indices.is_empty() {
        return Err(PlayError::backend(
            "navmesh bake requires non-empty vertices and indices",
        ));
    }
    if !vertices.len().is_multiple_of(3) {
        return Err(PlayError::backend(
            "navmesh bake 'vertices' length must be a multiple of 3 (flat x,y,z triples)",
        ));
    }
    if !indices.len().is_multiple_of(3) {
        return Err(PlayError::backend(
            "navmesh bake 'indices' length must be a multiple of 3 (triangles)",
        ));
    }
    let positions: Vec<Vec3> = vertices
        .as_chunks::<3>()
        .0
        .iter()
        .map(|c| Vec3::new(c[0], c[1], c[2]))
        .collect();
    let vertex_count = positions.len() as u32;
    if let Some(bad) = indices.iter().copied().find(|&i| i >= vertex_count) {
        return Err(PlayError::backend(format!(
            "navmesh bake index {bad} is out of range for {vertex_count} vertices"
        )));
    }

    let agent = AgentType {
        radius: params.agent_radius.unwrap_or(AgentType::default().radius),
        height: params.agent_height.unwrap_or(AgentType::default().height),
        step_height: params
            .agent_step_height
            .unwrap_or(AgentType::default().step_height),
        max_slope: params
            .agent_max_slope_degrees
            .map(f32::to_radians)
            .unwrap_or(AgentType::default().max_slope),
        ..AgentType::default()
    };
    let mut settings = NavMeshBakeSettings3D::default();
    if let Some(cell_size) = params.cell_size {
        settings.cell_size = cell_size;
    }
    if let Some(cell_height) = params.cell_height {
        settings.cell_height = cell_height;
    }
    if let Some(two_sided) = params.two_sided_surfaces {
        settings.two_sided_surfaces = two_sided;
    }

    let mut builder = NavMeshBuilder3D::new();
    builder.add_surface(BakeSurface {
        vertices: positions,
        indices: indices.to_vec(),
        area_override: None,
    });
    let navmesh = builder
        .bake(&agent, &settings)
        .map_err(|err| PlayError::backend(format!("navmesh bake failed: {err}")))?;

    let (min, max) = navmesh.bounds();
    Ok(NavBakeReport {
        polygon_count: navmesh.polygons().len(),
        vertex_count: navmesh.vertices().len(),
        bounds_min: [min.x, min.y, min.z],
        bounds_max: [max.x, max.y, max.z],
    })
}

#[cfg(test)]
#[path = "tests/bake/mod.rs"]
mod tests;
