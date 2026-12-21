use super::editing::parse_element_id;
use super::regions::fragment_top_nodes;
use super::*;

impl<S: Borrow<EditorSession>> GraphSession<S> {
    /// Whether the editor-internal Graph clipboard currently holds a fragment.
    /// Pure query; drives the Paste command's enablement.
    pub fn has_graph_clipboard(&self) -> bool {
        self.graph().clipboard.is_some()
    }

    /// The authored bounding box `[min_x, min_y, max_x, max_y]` of the stored
    /// clipboard fragment, or `None` when the clipboard is empty (or holds no
    /// positioned geometry). The shell reads the min corner to translate a
    /// surface-space paste target into the [`PasteFragment`](GraphCommand::PasteFragment)
    /// offset so the fragment's top-left lands under the cursor.
    pub fn graph_clipboard_bounds(&self) -> Option<[f32; 4]> {
        self.graph().clipboard.as_ref().and_then(graph_fragment_bounds)
    }
}

impl<S: BorrowMut<EditorSession>> GraphSession<S> {
    pub fn set_graph_viewport(&mut self, pan: [f32; 2], zoom: f32) -> EditorCommandResult {
        let Some(session_id) = self.graph().active else {
            return self.report_graph_error("Graph viewport update failed", GraphAuthoringError::NoOpenGraph);
        };
        self.set_graph_viewport_in_session(session_id, pan, zoom)
    }

    pub fn set_graph_viewport_in_session(
        &mut self,
        session_id: GraphSessionId,
        pan: [f32; 2],
        zoom: f32,
    ) -> EditorCommandResult {
        if !pan.into_iter().all(f32::is_finite) || !zoom.is_finite() || zoom <= 0.0 {
            return self.report_graph_error(
                "Graph viewport update failed",
                GraphAuthoringError::InvalidEdit(
                    "viewport pan and zoom must be finite, and zoom must be positive".to_string(),
                ),
            );
        }
        let Some(session) = self.graph_mut().session_mut(session_id) else {
            return self.report_graph_error(
                "Graph viewport update failed",
                GraphAuthoringError::UnknownSession(session_id),
            );
        };
        session.view_mut().set_viewport(pan, zoom);
        EditorCommandResult::succeeded("Graph viewport updated.", "graph", vec![EditorRefreshHint::Assets])
    }

    pub fn select_graph_element(&mut self, element: Option<GraphElementId>, additive: bool) -> EditorCommandResult {
        let Some(session_id) = self.graph().active else {
            return self.report_graph_error("Graph selection failed", GraphAuthoringError::NoOpenGraph);
        };
        self.select_graph_element_in_session(session_id, element, additive)
    }

    pub fn select_graph_element_in_session(
        &mut self,
        session_id: GraphSessionId,
        element: Option<GraphElementId>,
        additive: bool,
    ) -> EditorCommandResult {
        let Some(session) = self.graph_mut().session_mut(session_id) else {
            return self.report_graph_error(
                "Graph selection failed",
                GraphAuthoringError::UnknownSession(session_id),
            );
        };
        if let Some(element) = element
            && !session.view_holds(element)
        {
            return self.report_graph_error(
                "Graph selection failed",
                GraphAuthoringError::InvalidElementId(element.value().to_string()),
            );
        }
        session.view_mut().set_selection(element, additive);
        EditorCommandResult::succeeded(
            "Graph selection updated.",
            "graph",
            vec![EditorRefreshHint::Inspector, EditorRefreshHint::Assets],
        )
    }

    /// String adapter for shell/host surfaces. Stable IDs remain typed as soon
    /// as they cross the service boundary.
    pub fn select_graph_element_by_id(&mut self, kind: &str, id: &str, additive: bool) -> EditorCommandResult {
        let Some(session_id) = self.graph().active else {
            return self.report_graph_error("Graph selection failed", GraphAuthoringError::NoOpenGraph);
        };
        self.select_graph_element_by_id_in_session(session_id, kind, id, additive)
    }

    pub fn select_graph_element_by_id_in_session(
        &mut self,
        session_id: GraphSessionId,
        kind: &str,
        id: &str,
        additive: bool,
    ) -> EditorCommandResult {
        let element = if id.is_empty() {
            None
        } else {
            match parse_element_id(kind, id) {
                Ok(element) => Some(element),
                Err(error) => return self.report_graph_error("Graph selection failed", error),
            }
        };
        self.select_graph_element_in_session(session_id, element, additive)
    }

    /// Set-based selection for marquee and multi-select gestures: replace the
    /// selection with `elements` (or union them in when `additive`). Validated
    /// and routed through the same view-state path as the single-element select
    /// so the primary/selection invariants stay identical. An unknown element
    /// rejects the whole set, exactly as `select_graph_element` rejects one.
    pub fn select_graph_elements(&mut self, elements: Vec<GraphElementId>, additive: bool) -> EditorCommandResult {
        let Some(session) = self.graph().active_session() else {
            return self.report_graph_error("Graph selection failed", GraphAuthoringError::NoOpenGraph);
        };
        if let Some(invalid) = elements.iter().find(|element| !session.view_holds(**element)) {
            let invalid = invalid.value().to_string();
            return self.report_graph_error("Graph selection failed", GraphAuthoringError::InvalidElementId(invalid));
        }
        // Re-borrow mutably now that every element is known-valid; the immutable
        // borrow above ends here.
        self.graph_mut()
            .active_session_mut()
            .expect("graph session present")
            .view_mut()
            .set_selection_many(elements, additive);
        EditorCommandResult::succeeded(
            "Graph selection updated.",
            "graph",
            vec![EditorRefreshHint::Inspector, EditorRefreshHint::Assets],
        )
    }

    pub fn delete_selected_graph_elements(&mut self) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let Some(session_id) = self.graph().active else {
            return (
                self.report_graph_error("Graph delete failed", GraphAuthoringError::NoOpenGraph),
                None,
            );
        };
        self.delete_selected_graph_elements_in_session(session_id)
    }

    pub fn delete_selected_graph_elements_in_session(
        &mut self,
        session_id: GraphSessionId,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let Some(session) = self.graph().session(session_id) else {
            return (
                self.report_graph_error("Graph delete failed", GraphAuthoringError::UnknownSession(session_id)),
                None,
            );
        };
        let elements = session.snapshot().view.selection.into_iter().collect::<Vec<_>>();
        if elements.is_empty() {
            return (
                EditorCommandResult::no_op("No Graph elements are selected.", "graph", GRAPH_REFRESH_HINTS.to_vec()),
                None,
            );
        }
        self.delete_graph_elements_in_session(session_id, elements)
    }

    /// Copy the current Graph selection into the editor-internal clipboard.
    ///
    /// Pure capture: no document mutation and no transaction, so copy never
    /// touches undo history. The selection is snapshotted into a domain-agnostic
    /// [`GraphFragment`](acacia_graph::GraphFragment) -- nodes/variables/groups/
    /// notes plus only the edges whose both endpoints are selected. An empty
    /// selection, or one naming only ports/edges (which carry nothing on their
    /// own), is a clean no-op that leaves any previously copied fragment intact.
    pub fn copy_graph_selection(&mut self) -> EditorCommandResult {
        let Some(session) = self.graph().active_session() else {
            return self.report_graph_error("Graph copy failed", GraphAuthoringError::NoOpenGraph);
        };
        let snapshot = session.snapshot();
        let fragment =
            acacia_graph::GraphFragment::from_selection(&snapshot.document, snapshot.view.selection.iter().copied());
        if fragment_is_empty(&fragment) {
            return EditorCommandResult::no_op("No Graph elements are selected to copy.", "graph", Vec::new());
        }
        let count = fragment.nodes.len() + fragment.variables.len() + fragment.groups.len() + fragment.notes.len();
        self.graph_mut().clipboard = Some(fragment);
        EditorCommandResult::succeeded(format!("Copied {count} Graph element(s)."), "graph", Vec::new())
    }

    /// Paste the stored clipboard fragment into the open Graph, offset by
    /// `offset` (authored units, applied verbatim). Commits as a single
    /// journaled transaction -- one undo step -- then replaces the selection with
    /// the freshly-pasted elements. A missing session, empty clipboard, or
    /// non-finite offset fails/no-ops cleanly without touching the document.
    pub fn paste_graph_clipboard(&mut self, offset: [f32; 2]) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let fragment = self.graph().clipboard.clone();
        self.paste_graph_fragment(
            fragment,
            offset,
            "Paste Graph selection",
            "The Graph clipboard is empty.",
        )
    }

    /// Duplicate the current Graph selection, offset by `offset` (the shell fixes
    /// this at `[40, 40]` so the copy sits visibly beside the original). Copy and
    /// paste in ONE undo step, built from a LOCAL fragment so the stored
    /// clipboard is left untouched -- a duplicate never overwrites what the user
    /// last copied. The freshly-created elements become the new selection.
    pub fn duplicate_graph_selection(&mut self, offset: [f32; 2]) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let Some(session) = self.graph().active_session() else {
            return (
                self.report_graph_error("Graph duplicate failed", GraphAuthoringError::NoOpenGraph),
                None,
            );
        };
        let snapshot = session.snapshot();
        let fragment =
            acacia_graph::GraphFragment::from_selection(&snapshot.document, snapshot.view.selection.iter().copied());
        self.paste_graph_fragment(
            Some(fragment),
            offset,
            "Duplicate Graph selection",
            "No Graph elements are selected to duplicate.",
        )
    }

    /// Shared body for paste and duplicate: guard the offset and fragment, commit
    /// one `PasteFragment` transaction, then select the created elements. Ports
    /// are excluded from the post-paste selection -- they are node sub-elements,
    /// never independently selectable -- matching every other selection path.
    fn paste_graph_fragment(
        &mut self,
        fragment: Option<acacia_graph::GraphFragment>,
        offset: [f32; 2],
        label: &str,
        empty_message: &str,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        if !offset[0].is_finite() || !offset[1].is_finite() {
            return (
                self.report_graph_error(
                    "Graph paste failed",
                    GraphAuthoringError::InvalidEdit("paste offset must contain finite values".to_string()),
                ),
                None,
            );
        }
        let fragment = match fragment {
            Some(fragment) if !fragment_is_empty(&fragment) => fragment,
            _ => {
                return (
                    EditorCommandResult::no_op(empty_message, "graph", GRAPH_REFRESH_HINTS.to_vec()),
                    None,
                );
            }
        };
        let (fragment, parent) = match self.fragment_for_region(fragment) {
            Ok(placed) => placed,
            Err(error) => return (self.report_graph_error("Graph paste failed", error), None),
        };
        let (result, outcome) = self.apply_graph_commands(
            label,
            vec![GraphCommand::PasteFragment {
                fragment,
                offset,
                parent,
            }],
        );
        if let Some(outcome) = &outcome {
            let session = self.graph().active_session();
            let pasted: Vec<GraphElementId> = outcome
                .created
                .iter()
                .copied()
                .filter(|element| !matches!(element, GraphElementId::Port(_)))
                .filter(|element| session.is_some_and(|session| session.view_holds(*element)))
                .collect();
            if !pasted.is_empty() {
                let _ = self.select_graph_elements(pasted, false);
            }
        }
        (result, outcome)
    }

    pub fn frame_graph_selection(&mut self) -> EditorCommandResult {
        self.frame_graph_selection_in_viewport([1000.0, 700.0], [0.0, 0.0])
    }

    pub fn frame_graph_selection_in_session(&mut self, session_id: GraphSessionId) -> EditorCommandResult {
        self.frame_graph_selection_in_viewport_for_session(session_id, [1000.0, 700.0], [0.0, 0.0])
    }

    /// Frame the current selection in the concrete projection surface used by
    /// an editor host. `projection_origin` converts authored graph coordinates
    /// into the HTML surface coordinate system; both values are transient view
    /// facts and never enter Graph source or undo history.
    pub fn frame_graph_selection_in_viewport(
        &mut self,
        viewport_size: [f32; 2],
        projection_origin: [f32; 2],
    ) -> EditorCommandResult {
        let Some(session_id) = self.graph().active else {
            return self.report_graph_error("Frame Graph selection failed", GraphAuthoringError::NoOpenGraph);
        };
        self.frame_graph_selection_in_viewport_for_session(session_id, viewport_size, projection_origin)
    }

    pub fn frame_graph_selection_in_viewport_for_session(
        &mut self,
        session_id: GraphSessionId,
        viewport_size: [f32; 2],
        projection_origin: [f32; 2],
    ) -> EditorCommandResult {
        if !viewport_size.into_iter().all(f32::is_finite)
            || !projection_origin.into_iter().all(f32::is_finite)
            || viewport_size.into_iter().any(|extent| extent <= 0.0)
        {
            return self.report_graph_error(
                "Frame Graph selection failed",
                GraphAuthoringError::InvalidEdit(
                    "frame viewport size must be positive and all frame coordinates must be finite".to_string(),
                ),
            );
        }
        let Some(session) = self.graph_mut().session_mut(session_id) else {
            return self.report_graph_error(
                "Frame Graph selection failed",
                GraphAuthoringError::UnknownSession(session_id),
            );
        };
        let snapshot = session.snapshot();
        let bounds = graph_selection_bounds(&snapshot.region_document(), &snapshot.view.selection);
        let Some([min_x, min_y, max_x, max_y]) = bounds else {
            return EditorCommandResult::no_op(
                "The Graph has no frameable elements.",
                "graph",
                vec![EditorRefreshHint::Assets],
            );
        };
        let width = (max_x - min_x).max(1.0);
        let height = (max_y - min_y).max(1.0);
        let padding = 48.0_f32.min(viewport_size[0].min(viewport_size[1]) * 0.2);
        let available_width = (viewport_size[0] - padding * 2.0).max(1.0);
        let available_height = (viewport_size[1] - padding * 2.0).max(1.0);
        let zoom = (available_width / width).min(available_height / height).clamp(0.2, 4.0);
        let center = [
            (min_x + max_x) * 0.5 + projection_origin[0],
            (min_y + max_y) * 0.5 + projection_origin[1],
        ];
        let pan = [
            viewport_size[0] * 0.5 - center[0] * zoom,
            viewport_size[1] * 0.5 - center[1] * zoom,
        ];
        session.view_mut().set_viewport(pan, zoom);
        EditorCommandResult::succeeded("Framed Graph selection.", "graph", vec![EditorRefreshHint::Assets])
    }
}

/// Whether a fragment carries no positioned/authorable content. Ports are not
/// counted -- they exist only embedded in nodes -- so a fragment with no nodes,
/// variables, groups, or notes has nothing to paste.
fn fragment_is_empty(fragment: &acacia_graph::GraphFragment) -> bool {
    fragment.nodes.is_empty()
        && fragment.variables.is_empty()
        && fragment.groups.is_empty()
        && fragment.notes.is_empty()
}

/// Authored bounding box `[min_x, min_y, max_x, max_y]` of a clipboard fragment,
/// spanning its top nodes, groups, and notes (variables carry no canvas geometry).
/// Mirrors [`graph_selection_bounds`]'s rect maths so paste placement matches
/// selection framing. `None` when the fragment has no positioned geometry.
fn graph_fragment_bounds(fragment: &acacia_graph::GraphFragment) -> Option<[f32; 4]> {
    let mut bounds: Option<[f32; 4]> = None;
    let include = |bounds: &mut Option<[f32; 4]>, rect: [f32; 4]| {
        let [x, y, width, height] = rect;
        let candidate = [x, y, x + width.max(1.0), y + height.max(1.0)];
        *bounds = Some(match *bounds {
            Some(current) => [
                current[0].min(candidate[0]),
                current[1].min(candidate[1]),
                current[2].max(candidate[2]),
                current[3].max(candidate[3]),
            ],
            None => candidate,
        });
    };
    for node in fragment_top_nodes(fragment) {
        let size = node.authored_size.unwrap_or([220.0, 128.0]);
        include(&mut bounds, [node.position[0], node.position[1], size[0], size[1]]);
    }
    for group in &fragment.groups {
        include(&mut bounds, group.bounds);
    }
    for note in &fragment.notes {
        include(
            &mut bounds,
            [note.position[0], note.position[1], note.size[0], note.size[1]],
        );
    }
    bounds
}

fn graph_selection_bounds(
    graph: &acacia_graph::GraphDocument,
    selection: &std::collections::BTreeSet<GraphElementId>,
) -> Option<[f32; 4]> {
    let mut bounds: Option<[f32; 4]> = None;
    let include = |bounds: &mut Option<[f32; 4]>, rect: [f32; 4]| {
        let [x, y, width, height] = rect;
        let candidate = [x, y, x + width.max(1.0), y + height.max(1.0)];
        *bounds = Some(match *bounds {
            Some(current) => [
                current[0].min(candidate[0]),
                current[1].min(candidate[1]),
                current[2].max(candidate[2]),
                current[3].max(candidate[3]),
            ],
            None => candidate,
        });
    };
    let node_rect = |node: &GraphNode| {
        let size = node.authored_size.unwrap_or([220.0, 128.0]);
        [node.position[0], node.position[1], size[0], size[1]]
    };

    if selection.is_empty() {
        for node in &graph.nodes {
            include(&mut bounds, node_rect(node));
        }
        for group in &graph.groups {
            include(&mut bounds, group.bounds);
        }
        for note in &graph.notes {
            include(
                &mut bounds,
                [note.position[0], note.position[1], note.size[0], note.size[1]],
            );
        }
        return bounds;
    }

    for element in selection {
        match *element {
            GraphElementId::Node(id) => {
                if let Some(node) = graph.node(id) {
                    include(&mut bounds, node_rect(node));
                }
            }
            GraphElementId::Port(id) => {
                if let Some((node, _)) = graph.port(id) {
                    include(&mut bounds, node_rect(node));
                }
            }
            GraphElementId::Edge(id) => {
                if let Some(edge) = graph.edges.iter().find(|edge| edge.id == id) {
                    for node_id in [edge.from.node, edge.to.node] {
                        if let Some(node) = graph.node(node_id) {
                            include(&mut bounds, node_rect(node));
                        }
                    }
                }
            }
            GraphElementId::Group(id) => {
                if let Some(group) = graph.groups.iter().find(|group| group.id == id) {
                    include(&mut bounds, group.bounds);
                }
            }
            GraphElementId::Note(id) => {
                if let Some(note) = graph.notes.iter().find(|note| note.id == id) {
                    include(
                        &mut bounds,
                        [note.position[0], note.position[1], note.size[0], note.size[1]],
                    );
                }
            }
            GraphElementId::Variable(_) => {}
        }
    }
    bounds
}
