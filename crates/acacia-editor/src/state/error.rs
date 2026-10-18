/// The single source for the dimension hierarchy rule sentence. Every
/// dimension-edge violation message ends with this clause so the rule text
/// lives in exactly one place; only the framing prefix ("cannot reparent .."
/// vs "cannot create ..") varies per call site.
pub(super) const DIMENSION_EDGE_RULE: &str = "2D and 3D nodes cannot parent each other";

#[derive(Debug, thiserror::Error)]
pub enum EditorStateError {
    #[error("no editable world document is loaded")]
    NoWorldDocument,

    #[error("no world node is selected")]
    NoSelectedNode,

    #[error("invalid node id '{0}'")]
    InvalidNodeId(String),

    #[error("invalid parent node id '{0}'")]
    InvalidParentNodeId(String),

    #[error("world must contain at least one root node, found {0}")]
    InvalidRootCount(usize),

    #[error("node id '{0}' appears more than once")]
    DuplicateNodeId(String),

    #[error("node '{node_id}' references missing parent '{parent_id}'")]
    MissingParent { node_id: String, parent_id: String },

    #[error("node hierarchy contains a cycle involving '{0}'")]
    CyclicHierarchy(String),

    #[error("node '{node_id}' has invalid name: {message}")]
    InvalidNodeName { node_id: String, message: String },

    #[error("node '{node_id}' has invalid transform: {message}")]
    InvalidTransform { node_id: String, message: String },

    #[error("invalid transform value '{value}': {message}")]
    InvalidTransformInput { value: String, message: String },

    #[error("invalid script name '{0}'")]
    InvalidScriptName(String),

    #[error("compiled script '{0}' was not found in the script manifest")]
    MissingScriptBehavior(String),

    #[error("compiled script discovery is unavailable: {0}")]
    ScriptBehaviorDiscoveryUnavailable(String),

    #[error("component '{0}' is not in the descriptor manifest")]
    UnknownComponent(String),

    #[error("component '{component}' has no field '{field}'")]
    UnknownComponentField { component: String, field: String },

    #[error("component '{0}' is not attached to the selected node")]
    ComponentNotAttached(String),

    #[error("invalid value '{value}' for {component}.{field}: {message}")]
    InvalidComponentInput {
        component: String,
        field: String,
        value: String,
        message: String,
    },

    #[error("script '{script}' is not attached to the selected node")]
    UnknownScript { script: String },

    #[error("script '{script}' is not stored as a field table")]
    InvalidScriptTable { script: String },

    #[error("script '{script}' has no field '{field}'")]
    UnknownScriptField { script: String, field: String },

    #[error("invalid value '{value}' for {script}.{field}: {message}")]
    InvalidScriptFieldValue {
        script: String,
        field: String,
        value: String,
        message: String,
    },

    #[error("node '{node_id}' has an invalid serialized-reference graph: {message}")]
    InvalidReferenceGraph { node_id: String, message: String },

    #[error("node '{0}' is not part of a node instance")]
    NotNodeInstance(String),

    #[error("node instance '{node_id}' has invalid overrides: {source}")]
    InvalidNodeInstanceOverrides {
        node_id: String,
        #[source]
        source: acacia_node::NodeError,
    },

    #[error("node asset source '{0}' is unavailable")]
    NodeAssetSourceUnavailable(String),

    #[error("node asset source '{path}' is invalid: {message}")]
    InvalidNodeAssetSource { path: String, message: String },

    #[error(
        "cannot reparent {child} ({child_dim}) under {parent} ({parent_dim}): {}",
        DIMENSION_EDGE_RULE
    )]
    MixedDimensionReparent {
        child: String,
        child_dim: &'static str,
        parent: String,
        parent_dim: &'static str,
    },

    /// A create/placement edge violation. Unlike [`Self::MixedDimensionReparent`]
    /// it never names the new node's transient id (the create is rolled back, so
    /// the id is never observable) and reads as a creation error.
    #[error(
        "cannot create a {child_dim} node under {parent} ({parent_dim}): {}",
        DIMENSION_EDGE_RULE
    )]
    MixedDimensionCreate {
        child_dim: &'static str,
        parent: String,
        parent_dim: &'static str,
    },

    #[error(
        "component '{component}' ({component_dim}) cannot attach to {node} \
         ({node_dim} node): a {node_dim} node accepts only matching-dimension \
         components"
    )]
    ComponentDimensionMismatch {
        component: String,
        component_dim: &'static str,
        node: String,
        node_dim: &'static str,
    },

    #[error("script '{script}' cannot attach to {node} ({node_dim} node): {reason}")]
    ScriptDimensionMismatch {
        script: String,
        node: String,
        node_dim: &'static str,
        reason: &'static str,
    },

    #[error("'{dependent}' requires '{required}', which {reason}")]
    UnresolvedRequirement {
        dependent: String,
        required: String,
        reason: String,
    },

    #[error("cannot remove '{required}' while '{dependent}' on the same node requires it")]
    RequiredByAttached { required: String, dependent: String },

    #[error(
        "a general node has no transform of any kind, so it cannot be created with \
         a transform; create a 2D or 3D node to place it"
    )]
    GeneralNodeTransform,
}
