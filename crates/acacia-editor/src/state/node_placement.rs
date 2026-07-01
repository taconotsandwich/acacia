/// Where a freshly created world node should attach. The two surfaces that
/// create nodes want different defaults when no explicit parent is given, and
/// conflating them ("no parent" meaning both "top level" and "use the
/// selection") is what made the headless protocol place nodes
/// non-deterministically. Making the intent explicit at the single create entry
/// point keeps the GUI's selection-aware behavior while giving the protocol a
/// deterministic top-level default.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NewNodeParent<'a> {
    /// Attach at the top level of the open node file (file root), independent of
    /// the current selection. The deterministic default the headless control
    /// protocol uses when a caller omits (or nulls) the parent.
    TopLevel,
    /// Attach under this explicit parent node id.
    Under(&'a str),
    /// Attach under the current selection when one exists, else at the top level.
    /// The in-process editor shell's create actions use this so a new node lands
    /// under whatever the user has selected, matching long-standing GUI behavior.
    SelectionOrTopLevel,
}

/// How a dimension-edge violation should be framed for the user. The structural
/// rule itself is one source (`validate_dimension_edge_kinds`); only the
/// message prefix differs between moving an existing node and placing a new one.
#[derive(Clone, Copy, Debug)]
pub(super) enum DimensionEdgeFraming<'a> {
    /// A structural reparent of an existing node; names the moved child id.
    Reparent { child_id: &'a str },
    /// A creation/placement of a new node (bare create or node-asset
    /// instantiate). The new node's id is transient and rolled back on failure,
    /// so it is never named; the message reads as a creation error.
    Create,
}
