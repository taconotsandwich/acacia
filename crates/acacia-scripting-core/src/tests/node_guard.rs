use acacia_ecs::node_guard::{NodeDimensionLookupFn, NodeGuardHooks};
use acacia_script_fields::node_guard::{DIMENSION_2D, DIMENSION_3D};

pub(crate) fn test_hooks(lookup: NodeDimensionLookupFn) -> NodeGuardHooks {
    NodeGuardHooks {
        dimension_lookup: lookup,
        edge_rule: |child, parent| {
            !matches!(
                (child, parent),
                (DIMENSION_2D, DIMENSION_3D) | (DIMENSION_3D, DIMENSION_2D)
            )
        },
        pending_dimension_lookup: None,
        on_set_parent: |_, _| {},
    }
}
