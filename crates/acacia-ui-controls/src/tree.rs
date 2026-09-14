#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreeDropZone {
    Before,
    Inside,
    After,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TreeDropTarget {
    pub index: usize,
    pub zone: TreeDropZone,
}

/// Resolve a captured pointer in a uniform-height tree into a visible row and
/// insertion zone. Positions outside the list select its first/last boundary.
pub fn tree_drop_target(
    source_index: i32,
    local_y: f32,
    row_height: f32,
    count: usize,
) -> Option<TreeDropTarget> {
    if count == 0 || !local_y.is_finite() || !row_height.is_finite() || row_height <= 0.0 {
        return None;
    }
    let rows = source_index as f64 + f64::from(local_y) / f64::from(row_height);
    if rows < 0.0 {
        return Some(TreeDropTarget {
            index: 0,
            zone: TreeDropZone::Before,
        });
    }
    if rows >= count as f64 {
        return Some(TreeDropTarget {
            index: count - 1,
            zone: TreeDropZone::After,
        });
    }
    let index = rows.floor() as usize;
    let fraction = rows - index as f64;
    let zone = if fraction < 0.33 {
        TreeDropZone::Before
    } else if fraction > 0.66 {
        TreeDropZone::After
    } else {
        TreeDropZone::Inside
    };
    Some(TreeDropTarget { index, zone })
}

#[cfg(test)]
#[path = "tests/tree.rs"]
mod tests;
