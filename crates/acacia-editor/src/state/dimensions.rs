use acacia_api_desc::ComponentDimension;

/// The authoring node kind. The editor reuses the engine's authoritative
/// [`acacia_node::NodeDimension`] (`General`/`D2`/`D3`) rather than carrying a
/// parallel enum, so the kind-vs-kind hierarchy rule lives in exactly one place
/// engine-wide (see [`acacia_node::validate_dimension_edge_kinds`]). A general
/// node has no transform component of any kind; a 2D node carries `transform_2d`;
/// a 3D node carries `transform_3d`. The kind is fixed at creation and never
/// inferred from transform-key presence (presence cannot distinguish a general
/// node from a half-constructed dimensional one). See `V1 node-dimensionality invariant`.
pub use acacia_node::NodeDimension;

/// Short human label for a node kind, used in console/diagnostic messages and
/// status text. The engine enum exposes only the lowercase serialized key
/// (`"general"`/`"2d"`/`"3d"`); this is the editor's title-cased presentation.
pub fn dimension_label(dimension: NodeDimension) -> &'static str {
    match dimension {
        NodeDimension::General => "General",
        NodeDimension::D2 => "2D",
        NodeDimension::D3 => "3D",
    }
}

/// Display title for the built-in Transform inspector section, matching the
/// node's concrete transform type (`Transform2D`/`Transform3D`) the way every
/// other component reads as its real type name.
pub fn transform_section_title(dimension: NodeDimension) -> &'static str {
    match dimension {
        NodeDimension::General => unreachable!("general nodes do not expose a transform section"),
        NodeDimension::D2 => "Transform2D",
        NodeDimension::D3 => "Transform3D",
    }
}

/// Short human label for a component's dimension requirement, for diagnostics.
pub fn component_dimension_label(dimension: ComponentDimension) -> &'static str {
    match dimension {
        ComponentDimension::Any => "Any",
        ComponentDimension::Requires2D => "2D",
        ComponentDimension::Requires3D => "3D",
    }
}

/// Whether a component of `requirement` may attach to a node of `node_dim`.
///
/// `Any` components attach anywhere (the only kind a general node accepts);
/// `Requires2D`/`Requires3D` need a matching dimensional node and are rejected
/// on a general node (which has no transform). This is the single rule both the
/// Add Component picker filter and the attach-path enforcement consult. See
/// `V1 node-dimensionality invariant` ("Component classification").
pub fn component_attaches_to(requirement: ComponentDimension, node_dim: NodeDimension) -> bool {
    match requirement {
        ComponentDimension::Any => true,
        ComponentDimension::Requires2D => node_dim == NodeDimension::D2,
        ComponentDimension::Requires3D => node_dim == NodeDimension::D3,
    }
}
