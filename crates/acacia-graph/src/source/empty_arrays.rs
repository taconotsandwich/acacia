use super::{GraphDocument, GraphSourceDocument, GraphSourceEdit, GraphSourceEditError};
use toml_edit::Table;

impl GraphSourceDocument {
    /// TOML cannot extend an inline empty array with array-of-table blocks.
    /// Remove only declarations becoming nonempty before using the existing
    /// block spans, so replacing a node base cannot overlap a ports removal.
    pub(super) fn without_replaced_empty_arrays(
        &self,
        candidate: &GraphDocument,
    ) -> Result<Option<Self>, GraphSourceEditError> {
        let mut edit = self.edit();
        for (key, populated) in [
            ("nodes", !candidate.nodes.is_empty()),
            ("edges", !candidate.edges.is_empty()),
            ("variables", !candidate.variables.is_empty()),
            ("groups", !candidate.groups.is_empty()),
            ("notes", !candidate.notes.is_empty()),
        ] {
            if populated {
                remove_empty_array(self.syntax.as_table(), key, &mut edit);
            }
        }
        if let Some(nodes) = self
            .syntax
            .get("nodes")
            .and_then(|item| item.as_array_of_tables())
        {
            for node in nodes {
                let Some(id) = node.get("id").and_then(|item| item.as_str()) else {
                    continue;
                };
                let Some(candidate) = candidate
                    .nodes
                    .iter()
                    .find(|candidate| candidate.id.to_string() == id)
                else {
                    continue;
                };
                if !candidate.ports.is_empty() {
                    remove_empty_array(node, "ports", &mut edit);
                }
            }
        }
        if edit.splices().is_empty() {
            Ok(None)
        } else {
            edit.commit().map(Some)
        }
    }
}

fn remove_empty_array(table: &Table, key: &str, edit: &mut GraphSourceEdit<'_>) {
    let Some(array) = table.get(key).and_then(|item| item.as_array()) else {
        return;
    };
    if !array.is_empty() {
        return;
    }
    if let (Some(key_span), Some(value_span)) =
        (table.key(key).and_then(|key| key.span()), array.span())
    {
        edit.splice(key_span.start..value_span.end, Vec::new());
    }
}
