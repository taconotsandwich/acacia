use super::*;

pub(super) fn collect_element_ids(nodes: &[RawElement], out: &mut HashSet<String>) {
    for node in nodes {
        if let Some(id) = &node.id {
            out.insert(id.clone());
        }
        collect_element_ids(&node.children, out);
    }
}

/// Replace every `data-acacia-id` value in `block` with a fresh id unique
/// against `taken` (which is extended with each id as it is minted). Returns the
/// re-stamped block and the id assigned to its root element.
pub(super) fn restamp_authoring_ids(
    block: &str,
    taken: &mut HashSet<String>,
) -> Result<(String, String), HtmlSpanError> {
    let tree = scan_elements(block)?;
    let bytes = block.as_bytes();
    let mut spans = Vec::new();
    collect_authoring_id_spans(&tree, block, bytes, &mut spans)?;

    let mut edits = Vec::with_capacity(spans.len());
    let mut root_id = None;
    for (value_range, quote, old_id) in spans {
        let fresh = fresh_copy_id(&old_id, taken);
        if root_id.is_none() {
            root_id = Some(fresh.clone());
        }
        edits.push((
            value_range.start,
            value_range.end,
            escape_attribute_value(&fresh, quote),
        ));
    }
    let root_id = root_id.ok_or(HtmlSpanError::UnlocatableSpan {
        element: String::new(),
        span: "data-acacia-id",
    })?;
    Ok((apply_disjoint_edits(block, edits), root_id))
}

/// Pre-order walk collecting, for each element that carries a `data-acacia-id`,
/// the value byte-range, its quote character, and its current id. Pre-order puts
/// the subtree root first so its fresh id is the returned root id.
pub(super) fn collect_authoring_id_spans(
    nodes: &[RawElement],
    block: &str,
    bytes: &[u8],
    out: &mut Vec<(Range<usize>, u8, String)>,
) -> Result<(), HtmlSpanError> {
    for node in nodes {
        if let Some(id) = &node.id {
            let attrs = scan_attributes(bytes, &node.open_span)?;
            if let Some(attr) = attrs.iter().find(|attr| {
                block[attr.name_range.clone()].eq_ignore_ascii_case(LOCAL_ID_ATTRIBUTE)
            }) {
                if let Some(value_range) = attr.value_range.clone() {
                    out.push((value_range, attr.quote.unwrap_or(b'"'), id.clone()));
                }
            }
        }
        collect_authoring_id_spans(&node.children, block, bytes, out)?;
    }
    Ok(())
}

pub(super) fn fresh_copy_id(base: &str, taken: &mut HashSet<String>) -> String {
    let candidate = format!("{base}-copy");
    if taken.insert(candidate.clone()) {
        return candidate;
    }
    for index in 2.. {
        let candidate = format!("{base}-copy-{index}");
        if taken.insert(candidate.clone()) {
            return candidate;
        }
    }
    unreachable!("unbounded id suffix search should always find a free id")
}
