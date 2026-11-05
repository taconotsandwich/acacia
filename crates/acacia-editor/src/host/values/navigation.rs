use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
};

use super::object;

/// A navmesh bake as a route asks for it.
pub struct NavBakeRequest {
    pub vertices: Vec<f32>,
    pub indices: Vec<u32>,
    pub params: crate::play::NavBakeParams,
}

pub fn nav_bake_request(request: &EditorHostRequest) -> Result<NavBakeRequest, EditorHostResponse> {
    let Some(vertices) = f32_list_arg(request, "vertices") else {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            "Bake requires a 'vertices' list of numbers (flat x, y, z triples).",
        ));
    };
    let Some(indices) = u32_list_arg(request, "indices") else {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            "Bake requires an 'indices' list of non-negative integers (3 per triangle).",
        ));
    };
    Ok(NavBakeRequest {
        vertices,
        indices,
        params: crate::play::NavBakeParams {
            cell_size: optional_f32_arg(request, "cellSize"),
            cell_height: optional_f32_arg(request, "cellHeight"),
            agent_radius: optional_f32_arg(request, "agentRadius"),
            agent_height: optional_f32_arg(request, "agentHeight"),
            agent_step_height: optional_f32_arg(request, "agentStepHeight"),
            agent_max_slope_degrees: optional_f32_arg(request, "agentMaxSlopeDegrees"),
            two_sided_surfaces: request
                .arguments
                .get("twoSided")
                .and_then(EditorHostValue::as_bool),
        },
    })
}

pub fn nav_bake_message(report: &crate::play::NavBakeReport) -> String {
    format!(
        "Baked a navmesh of {} polygons and {} vertices.",
        report.polygon_count, report.vertex_count
    )
}

/// Parse a flat list of numbers (ints or floats) into `f32`s. Returns `None`
/// if the argument is absent, not a list, or contains a non-numeric element.
fn f32_list_arg(request: &EditorHostRequest, name: &str) -> Option<Vec<f32>> {
    match request.arguments.get(name) {
        Some(EditorHostValue::List(items)) => {
            items.iter().map(|v| v.as_f64().map(|n| n as f32)).collect()
        }
        _ => None,
    }
}

/// Parse a flat list of non-negative integers into `u32`s. Returns `None` if
/// the argument is absent, not a list, or contains a non-`u32` element.
fn u32_list_arg(request: &EditorHostRequest, name: &str) -> Option<Vec<u32>> {
    match request.arguments.get(name) {
        Some(EditorHostValue::List(items)) => items
            .iter()
            .map(|v| v.as_u64().and_then(|n| u32::try_from(n).ok()))
            .collect(),
        _ => None,
    }
}

/// Read an optional numeric argument as `f32`.
fn optional_f32_arg(request: &EditorHostRequest, name: &str) -> Option<f32> {
    request
        .arguments
        .get(name)
        .and_then(EditorHostValue::as_f64)
        .map(|n| n as f32)
}

pub fn nav_bake_report_value(report: &crate::play::NavBakeReport) -> EditorHostValue {
    object([
        ("polygonCount", (report.polygon_count as u64).into()),
        ("vertexCount", (report.vertex_count as u64).into()),
        ("boundsMin", float3_value(report.bounds_min)),
        ("boundsMax", float3_value(report.bounds_max)),
    ])
}

fn float3_value(values: [f32; 3]) -> EditorHostValue {
    EditorHostValue::List(
        values
            .iter()
            .map(|&v| EditorHostValue::F64(v as f64))
            .collect(),
    )
}
