use super::{route_arg, route_descriptor};
use crate::host::EditorHostValue;

#[cfg(feature = "editor-package-acacia-graph")]
#[path = "authoring/graph.rs"]
mod graph;

pub(super) fn descriptor(route: &str) -> Option<EditorHostValue> {
    #[cfg(feature = "editor-package-acacia-graph")]
    if let Some(descriptor) = graph::descriptor(route) {
        return Some(descriptor);
    }

    let descriptor = match route {

        #[cfg(any(
            feature = "editor-package-acacia-navigation2d",
            feature = "editor-package-acacia-navigation3d"
        ))]
        "Acacia.Editor.Authoring.Navigation.Bake" => route_descriptor(
            route,
            "query",
            "Bake a navmesh from triangle geometry and return the resulting mesh's polygon/vertex counts and bounds. A CPU bake that needs no active play session; requires a runtime backend with navigation support.",
            vec![
                route_arg(
                    "vertices",
                    "list<f64>",
                    true,
                    "Flat vertex positions as x, y, z triples (length divisible by 3).",
                ),
                route_arg(
                    "indices",
                    "list<u64>",
                    true,
                    "Triangle indices into vertices (3 per triangle).",
                ),
                route_arg("cellSize", "f64", false, "Horizontal voxel size (default 0.3)."),
                route_arg("cellHeight", "f64", false, "Vertical voxel size (default 0.2)."),
                route_arg("agentRadius", "f64", false, "Agent radius (default 0.5)."),
                route_arg("agentHeight", "f64", false, "Agent height (default 2.0)."),
                route_arg("agentStepHeight", "f64", false, "Max step height (default 0.4)."),
                route_arg(
                    "agentMaxSlopeDegrees",
                    "f64",
                    false,
                    "Max walkable slope in degrees (default 45).",
                ),
                route_arg(
                    "twoSided",
                    "bool",
                    false,
                    "Treat both face windings as walkable (default false; set when input winding is inconsistent).",
                ),
            ],
            "object: { polygonCount, vertexCount, boundsMin, boundsMax }",
            vec!["Errors on malformed geometry (lengths not multiples of 3, out-of-range index) or when no navigation-capable runtime backend is installed."],
        ),

        #[cfg(feature = "editor-package-acacia-render3d")]
        "Acacia.Editor.Authoring.Lighting.BakeProbes" => route_descriptor(
            route,
            "query",
            "Bake diffuse light-probe irradiance from analytic lights: for each probe position, sum an ambient term, every directional light, and every point light (inverse-square with a smooth range cutoff). A CPU bake that needs no play session, render device or window.",
            vec![
                route_arg(
                    "probes",
                    "list<[f64;3]>",
                    true,
                    "Probe positions to bake, each a [x, y, z] world-space point.",
                ),
                route_arg(
                    "ambient",
                    "[f64;3]",
                    false,
                    "Constant ambient irradiance [r, g, b] added to every probe (default [0,0,0]).",
                ),
                route_arg(
                    "directionalLights",
                    "list<object>",
                    false,
                    "Directional lights, each { color: [r,g,b], intensity }.",
                ),
                route_arg(
                    "pointLights",
                    "list<object>",
                    false,
                    "Point lights, each { position: [x,y,z], color: [r,g,b], intensity, range }.",
                ),
            ],
            "list of { position: [x,y,z], irradiance: [r,g,b] }",
            vec!["Errors when 'probes' is missing or an entry is not a 3-number list."],
        ),

        #[cfg(feature = "editor-package-acacia-render")]
        "Acacia.Editor.Authoring.ShaderGraph.Compile" => route_descriptor(
            route,
            "query",
            "Compile a shader node graph to a WGSL fragment shader. Each node evaluates to a vec4; the graph is the data model behind a visual shader editor and this is its codegen. Returns the generated WGSL source.",
            vec![
                route_arg(
                    "nodes",
                    "list<object>",
                    true,
                    "Graph nodes, each { id: u32, kind, ... }. kinds: 'color' {value:[r,g,b,a]}, 'scalar' {value}, 'uv', 'add'/'multiply' {a,b}, 'mix' {a,b,t} (a/b/t are node ids).",
                ),
                route_arg("output", "u32", true, "Id of the node whose value the shader returns."),
            ],
            "string: the generated WGSL fragment shader",
            vec!["Errors on an unknown node kind, a missing referenced node, a cycle, or no output node."],
        ),
        _ => return None,
    };
    Some(descriptor)
}
